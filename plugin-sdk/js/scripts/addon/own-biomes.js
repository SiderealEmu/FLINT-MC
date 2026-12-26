// The biomes of an add-on (`biomes`) and how they look and sound (the resource pack's `biomes`, `fogs` and `sounds`). Each becomes a
// biome as Java's data packs have them, which says itself which of the game's biomes it takes land from and what its ground is made
// of (src/world/worldgen/own_biomes.rs): so it is there for players of both editions, and beside those of other plugins.
import { ownBlock } from './api/ids.js'
import { allNamed, dimensionOf, joins, javaNamed, likeOf } from './biomes.js'
import { molang } from './molang.js'

const list = value => (value === undefined ? [] : Array.isArray(value) ? value : [value])

// How much of the land Mojang's server gives to a biome that asks for a certain `amount` (measured there; between these in a line).
const amounts = [[0, 0], [0.1, 0.022], [0.3, 0.257], [0.5, 0.524], [0.8, 0.898], [1, 1]]
function shareOf(amount) {
  const at = Math.max(1, amounts.findIndex(([a]) => a >= amount))
  const [[a, low], [b, high]] = [amounts[at - 1], amounts[at]]
  return Math.round((low + ((high - low) * (amount - a)) / (b - a)) * 1000) / 1000
}
// How wide its patches are there where `noise_frequency_scale` is 1.
const patch = 500

const seaLevel = 63
const height = text => Math.round(Number(molang(text, name => (name === 'variable.sea_level' ? seaLevel : undefined))) || 0)

// ----- the ground, in the words of Java's material rules -----

const several = rules => (rules.length === 1 ? rules[0] : { type: 'minecraft:sequence', sequence: rules })
const when = (condition, ...rules) => ({ type: 'minecraft:condition', if_true: condition, then_run: several(rules) })
const not = condition => ({ type: 'minecraft:not', invert: condition })
const depth = (surface, deep) => ({ type: 'minecraft:stone_depth', offset: 0, add_surface_depth: deep, secondary_depth_range: 0, surface_type: surface })
/** Whether the water is less than so many blocks deep. */
const shallow = (blocks, deep) => ({ type: 'minecraft:water', offset: -blocks, surface_depth_multiplier: deep ? -1 : 0, add_stone_depth: deep })
const above = y => ({ type: 'minecraft:y_above', anchor: { absolute: y }, surface_depth_multiplier: 0, add_stone_depth: false })
const between = (noise, min, max, everyHeight = false) => ({ type: 'minecraft:noise_threshold', noise, min_threshold: min, max_threshold: max, ...(everyHeight && { is_3d: true }) })
const most = 1e6

// What falls if nothing holds it, and what the game puts under it.
const held = { sand: 'sandstone', red_sand: 'red_sandstone', gravel: 'stone' }
const usual = { sea_floor_depth: 7, sea_floor_material: 'minecraft:gravel', foundation_material: 'minecraft:stone', mid_material: 'minecraft:dirt', top_material: 'minecraft:grass_block', sea_material: 'minecraft:water' }

// The frequency of an adjustment's noise is that of its shortest waves. The game's own biomes have the same ranges on both editions, so
// these are the noises that Java has for them: `0.0625` for podzol and bare stone, `0.03125` for gravel, `0.015` for calcite.
const spreads = { [-4]: 'minecraft:surface', [-5]: 'minecraft:gravel', [-6]: 'minecraft:calcite' }

class Ground {
  files = []

  constructor(id, name, block) {
    Object.assign(this, { id, name, block })
  }

  puts(material) {
    return { type: 'minecraft:block', result_state: this.block(material) }
  }

  /** A noise of the biome's own: the longest of its waves are so many blocks long, as 2 to the power of `-longest`. */
  noise(what, longest, amplitudes) {
    const [name, even] = [`${this.name}_${what}`, amplitudes.every(one => one === amplitudes[0])]
    const file = { base_amplitude: 0.94, base_octave: Math.min(0, Math.max(-12, longest)), octave_count: amplitudes.length, ...(!even && { amplitude_modifiers: amplitudes }) }
    const path = `${this.id}/worldgen/noise/${name}.json`
    if (!this.files.some(one => one.path === path)) this.files.push({ path, contents: JSON.stringify(file) })
    return `${this.id}:${name}`
  }

  /** The noise that says where an adjustment is. Those that go by the same frequency go by the same noise. */
  spread(often) {
    const shortest = Math.round(Math.log2(often > 0 ? often : 1))
    const waves = shortest > -5 ? 3 : 4
    return spreads[shortest] ?? this.noise(`spread${-shortest}`, shortest - waves + 1, Array(waves).fill(1))
  }

  /** What is under such a block where nothing else holds it. */
  held(material) {
    const under = held[String(material?.name ?? material).replace(/^minecraft:/, '')]
    return under ? [when(depth('ceiling', false), this.puts(`minecraft:${under}`))] : []
  }

  /** Land with something on top, something below it, and something else where the sea is deep. */
  land(of) {
    return [
      ...this.held(of.mid_material),
      when(depth('floor', false), when(shallow(1, false), when(shallow(0, false), this.puts(of.top_material)), this.puts(of.mid_material))),
      when(shallow(Math.max(1, of.sea_floor_depth - 1), true), when(depth('floor', true), this.puts(of.mid_material))),
      when(depth('floor', false), this.puts(of.sea_floor_material)),
    ]
  }

  /** Bands of clay, with sand at their feet: as Java has it, with the blocks that the biome names. */
  mesa(of) {
    const floor = depth('floor', false)
    const high = (y, deeper, stones) => ({ ...above(y), surface_depth_multiplier: deeper, add_stone_depth: stones })
    const patches = rule => [[-0.909, -0.5454], [-0.1818, 0.1818], [0.5454, 0.909]].map(([min, max]) => when(between('minecraft:surface', min, max), rule))
    const [bands, orange] = [{ type: 'minecraft:bandlands' }, this.puts('minecraft:orange_terracotta')]
    const [clay, white] = [this.puts(of.hard_clay_material ?? 'minecraft:terracotta'), this.puts(of.clay_material ?? 'minecraft:white_terracotta')]
    const wood = [...patches(this.puts('minecraft:coarse_dirt')), when(shallow(0, false), this.puts('minecraft:grass_block')), this.puts('minecraft:dirt')]
    return [
      ...(of.has_forest ? [when(floor, when(high(97, 2, false), ...wood))] : []),
      when(floor,
        when(above(256), orange),
        when(high(74, 1, true), ...patches(clay), bands),
        when(shallow(1, false), ...this.held(of.top_material), this.puts(of.top_material)),
        when(not({ type: 'minecraft:hole' }), orange),
        when(shallow(6, true), white),
        this.puts(of.sea_floor_material)),
      when(high(seaLevel, -1, true), when(above(seaLevel), when(not(high(74, 1, true)), orange)), bands),
      when(depth('floor', true), when(shallow(6, true), white)),
    ]
  }

  /** The Nether's kind: something on the floor, something under the ceiling. */
  capped(of) {
    const patches = materials => list(materials).map((one, i, all) => (i === all.length - 1 ? this.puts(one) : when(between('minecraft:nether_state_selector', 0.6 - (1.2 * (i + 1)) / all.length, most), this.puts(one))))
    return [
      ...(of.beach_material ? [when(above(30), when(not(above(35)), when(between('minecraft:patch', -0.012, most), when(depth('floor', false), this.puts(of.beach_material)))))] : []),
      when(depth('ceiling', true), ...patches(of.ceiling_materials)),
      when(depth('floor', true), ...patches(of.floor_materials)),
    ]
  }

  /** Blocks through and through, by a noise. */
  through({ noise_block_specifiers: blocks, noise_descriptor: { first_octave: octave = -4, amplitudes = [1] } = {} }) {
    const noise = this.noise(`through${this.files.length}`, octave, amplitudes)
    return list(blocks).map(({ block, range = {} }) => when(between(noise, range.min ?? -most, range.max ?? most, true), this.puts(block)))
  }

  /** All that a biome says about its ground. */
  of(components, nether) {
    const builder = components['minecraft:surface_builder']?.builder ?? components['minecraft:surface_parameters'] ?? {}
    const kind = String(builder.type ?? 'overworld').replace(/^minecraft:/, '')
    const below = components['minecraft:subsurface_builder']?.builder
    const rules = below?.noise_block_specifiers ? this.through(below) : []
    if (kind === 'noise_gradient') return several([...rules, ...this.through(builder)])
    if (kind === 'capped') return several([...rules, ...this.capped(builder)])
    // (A biome of the Nether that says nothing has the ground of the one it is like.)
    if (nether && !components['minecraft:surface_builder'] && !components['minecraft:surface_parameters']) return rules.length ? several(rules) : undefined
    const has = { ...usual, ...builder }
    const land = materials => (kind === 'mesa' ? this.mesa(materials) : this.land(materials))
    const top = []
    const deep = kind === 'swamp' ? (has.max_puddle_depth_below_sea_level ?? 1) : 0
    if (deep) top.push(when(depth('floor', false), when(above(seaLevel - deep), when(not(above(seaLevel)), when(between('minecraft:surface_swamp', 0, most), this.puts(has.sea_material))))))
    const { material, ...slopes } = components['minecraft:mountain_parameters']?.steep_material_adjustment ?? {}
    if (material && Object.values(slopes).includes(true)) top.push(when({ type: 'minecraft:steep' }, when(depth('floor', false), this.puts(material))))
    // (What comes later in the list counts where both are.)
    for (const { materials = {}, noise_range: noise, noise_frequency_scale: often = 1, height_range: heights } of [...list(components['minecraft:surface_material_adjustments']?.adjustments)].reverse()) {
      let rule = several(land({ ...has, ...materials }))
      if (heights) rule = when(above(height(heights[0])), when(not(above(height(heights[1]) + 1)), rule))
      if (noise) rule = when(between(this.spread(often), noise[0], noise[1]), rule)
      top.push(rule)
    }
    top.push(...land(has))
    rules.push(nether ? several(top) : when({ type: 'minecraft:above_preliminary_surface' }, ...top))
    const rock = this.block(has.foundation_material)
    if (!/^(minecraft:)?(stone|netherrack|deepslate)$/.test(rock.name)) {
      // (Down to where the stone turns dark; and the Nether's floor and roof stay.)
      const here = nether ? [above(5), not(above(123))] : [not({ type: 'minecraft:vertical_gradient', random_name: 'minecraft:deepslate', true_at_and_below: { absolute: 0 }, false_at_and_above: { absolute: 8 } })]
      rules.push(here.reduceRight((rule, condition) => when(condition, rule), this.puts(has.foundation_material)))
    }
    return several(rules)
  }
}

// ----- how it looks and sounds -----

// How much is in the air on Bedrock for a chance of 1 on Java (see src/plugin/biome_looks.rs).
const inTheAir = { ash: ['ash', 8], white_ash: ['white_ash', 17], red_spores: ['crimson_spore', 10], blue_spores: ['warped_spore', 17.5] }
const colour = value => (/^#[0-9a-f]{6}$/i.test(value) ? value.toLowerCase() : /^#[0-9a-f]{8}$/i.test(value) ? `#${value.slice(3).toLowerCase()}` : Array.isArray(value) ? `#${value.slice(0, 3).map(one => Math.round(one).toString(16).padStart(2, '0')).join('')}` : undefined)
const leaves = { swamp_foliage: '#6a7039', mangrove_swamp_foliage: '#8db127', birch: '#80a755', evergreen: '#619961' }

const full = id => (id.includes(':') ? id.toLowerCase() : `minecraft:${id.toLowerCase()}`)
const short = id => id.replace(/^.*:/, '')

class Looks {
  constructor(addon, sounds) {
    this.sounds = sounds
    const known = (folder, key) => new Map(addon.all(addon.resources, folder).flatMap(([, file]) => (file[key]?.description?.identifier ? [[full(file[key].description.identifier), file[key]]] : [])))
    this.biomes = known('biomes', 'minecraft:client_biome')
    this.fogs = known('fogs', 'minecraft:fog_settings')
    this.old = addon.merged('biomes_client.json', file => file.biomes ?? {})
    this.musics = addon.merged('sounds/music_definitions.json')
  }

  /** What there is about a biome in a file of its own, what in the list of all of them, as there was before, and a fog. */
  biome(id) {
    return this.biomes.get(id)?.components ?? {}
  }
  listed(id) {
    return this.old[id] ?? this.old[short(id)] ?? {}
  }
  fog(id) {
    return this.fogs.get(id)
  }
  music = name => this.musics[name]

  of(id, components) {
    const old = this.listed(id)
    const own = this.biome(id)
    const has = name => own[`minecraft:${name}`]
    const [effects, attributes, bedrock] = [{}, {}, {}]
    const set = (into, name, value) => value !== undefined && (into[name] = value)
    set(effects, 'water_color', colour(has('water_appearance')?.surface_color ?? old.water_surface_color))
    const { color: grass, grass_is_shaded: shaded } = has('grass_appearance') ?? {}
    if (shaded || grass?.color_map === 'swamp_grass') effects.grass_color_modifier = shaded ? 'dark_forest' : 'swamp'
    set(effects, 'grass_color', colour(grass))
    const foliage = has('foliage_appearance')?.color
    set(effects, 'foliage_color', colour(foliage) ?? leaves[foliage?.color_map])
    set(effects, 'dry_foliage_color', colour(has('dry_foliage_color')?.color))
    set(attributes, 'minecraft:visual/sky_color', colour(has('sky_color')?.sky_color))
    const fogId = has('fog_appearance')?.fog_identifier ?? old.fog_identifier
    const fog = fogId && this.fog(full(fogId))
    if (fog) {
      const { air, water } = fog.distance ?? {}
      set(attributes, 'minecraft:visual/fog_color', colour(air?.fog_color))
      if (air?.render_distance_type === 'fixed') {
        set(attributes, 'minecraft:visual/fog_start_distance', air.fog_start)
        set(attributes, 'minecraft:visual/fog_end_distance', air.fog_end)
      }
      set(attributes, 'minecraft:visual/water_fog_color', colour(water?.fog_color))
      if (water?.render_distance_type === 'fixed') set(attributes, 'minecraft:visual/water_fog_end_distance', water.fog_end)
    } else if (fogId?.startsWith('minecraft:')) {
      bedrock['minecraft:fog_appearance'] = { fog_identifier: fogId }
    }
    const air = Object.entries({ ...components['minecraft:climate'], ...has('precipitation') }).filter(([name, much]) => inTheAir[name] && much > 0)
    if (air.length) {
      attributes['minecraft:visual/ambient_particles'] = air.map(([name, much]) => ({ particle: { type: `minecraft:${inTheAir[name][0]}` }, probability: Math.min(1, much / inTheAir[name][1]) }))
    }
    const { loop, mood, addition } = has('ambient_sounds') ?? {}
    const sound = name => (name ? this.sounds.id(name) : undefined)
    const heard = {}
    set(heard, 'loop', sound(loop))
    if (sound(mood)) heard.mood = { sound: sound(mood), tick_delay: 6000, block_search_extent: 8, offset: 2 }
    if (sound(addition?.asset)) heard.additions = { sound: sound(addition.asset), tick_chance: addition.chance ?? 0.0111 }
    if (Object.keys(heard).length) attributes['minecraft:audio/ambient_sounds'] = heard
    const { music_definition: track, volume_multiplier: loud } = has('biome_music') ?? {}
    const { event_name: event = track && `music.game.${track}`, min_delay: min = 600, max_delay: max = 1200 } = this.music(track) ?? {}
    if (track === '') attributes['minecraft:audio/background_music'] = {}
    else if (sound(event)) attributes['minecraft:audio/background_music'] = { default: { sound: sound(event), min_delay: Math.round(min * 20), max_delay: Math.round(Math.max(min, max) * 20) } }
    set(attributes, 'minecraft:audio/music_volume', loud)
    // What only Bedrock's game has a word for.
    for (const what of ['atmosphere', 'color_grading', 'lighting', 'water']) {
      const name = has(`${what}_identifier`)?.[`${what}_identifier`]
      if (name?.startsWith('minecraft:')) bedrock[`minecraft:${what}_identifier`] = { [`${what}_identifier`]: name }
    }
    const clear = has('water_appearance')?.surface_opacity
    if (clear !== undefined) bedrock['minecraft:water_appearance'] = { surface_opacity: clear }
    if (grass?.color_map) bedrock['minecraft:grass_appearance'] = { color: { color_map: grass.color_map } }
    if (foliage?.color_map) bedrock['minecraft:foliage_appearance'] = { color: { color_map: foliage.color_map } }
    return { effects, attributes, ...(Object.keys(bedrock).length && { 'flint:bedrock': bedrock }) }
  }
}

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)
const changed = (now, was = {}) => Object.fromEntries(Object.entries(now).filter(([key, value]) => !same(value, was[key])))

/** The game's own biomes, with what an add-on says of them. */
class GamesLooks extends Looks {
  constructor(addon, sounds) {
    super(addon, sounds)
    this.game = addon.game
  }
  /** What the list of all biomes that a pack may have says of one that Mojang's does not. */
  listed(id) {
    return changed(super.listed(id), this.game.json('biomes_client.json')?.biomes?.[id])
  }
  biome(id) {
    const theirs = this.game.json(clientFile(id))?.['minecraft:client_biome']?.components ?? {}
    const { water_surface_color: surface_color, fog_identifier } = this.listed(id)
    return {
      ...theirs,
      ...(surface_color && { 'minecraft:water_appearance': { ...theirs['minecraft:water_appearance'], surface_color } }),
      ...(fog_identifier && { 'minecraft:fog_appearance': { fog_identifier } }),
      ...super.biome(id),
    }
  }
  fog(id) {
    return super.fog(id) ?? this.game.json(fogFile(id))?.['minecraft:fog_settings']
  }
  music = name => this.musics[name] ?? this.game.json('sounds/music_definitions.json')?.[name]
}
const clientFile = id => `biomes/${short(id)}.client_biome.json`
const fogFile = id => `fogs/${short(id).replace(/^fog_/, '')}_fog_setting.json`
const none = { resources: [], all: () => [], merged: () => ({}) }

/**
 * What the packs change of the game's own biomes, for Java players (Bedrock's game reads the packs itself), as files of a data
 * pack: the colours, the fog and the sounds that are not as in Mojang's files (many packs carry those along as they are), and
 * the climate, which is for players of both editions. `[{ path, contents }]`
 */
export function gameBiomes(addon, sounds) {
  const { game } = addon
  const now = new GamesLooks(addon, sounds)
  const climates = new Map(addon.all(addon.behaviours, 'biomes').flatMap(([, file]) => {
    const { description, components = {} } = file['minecraft:biome'] ?? {}
    const id = description?.identifier && full(description.identifier)
    return id && javaNamed(id) ? [[id, components]] : []
  }))
  const own = [...now.biomes.keys(), ...climates.keys(), ...Object.keys(now.old).map(full)].filter(javaNamed)
  const fogs = [...now.fogs.keys()].filter(id => id.startsWith('minecraft:'))
  // (Without Mojang's own nobody can say what is changed.)
  const games = (own.length || fogs.length) && game.json('biomes_client.json')?.biomes
  if (!games) return []

  game.ready(fogs.map(fogFile))
  const others = new Set(fogs.filter(id => !same(now.fogs.get(id), game.json(fogFile(id))?.['minecraft:fog_settings'])))
  const foggy = [...Object.entries(games).filter(([, { fog_identifier: fog }]) => fog && others.has(full(fog))).map(([id]) => full(id)), ...[...others].map(id => id.replace(/:fog_/, ':'))]
  const ids = [...new Set([...now.biomes.keys(), ...climates.keys(), ...foggy, ...Object.keys(now.old).map(full).filter(id => Object.keys(now.listed(id)).length)].filter(javaNamed))]
  const land = id => `behavior_pack/biomes/${short(id)}.biome.json`
  game.ready([...ids.map(clientFile), ...ids.filter(id => climates.has(id)).map(land)])
  const was = new GamesLooks({ ...none, game }, sounds)
  return ids.flatMap(id => {
    const theirs = climates.has(id) ? game.json(land(id))?.['minecraft:biome']?.components : undefined
    const own = (theirs && climates.get(id)) ?? {}
    const [a, b] = [now.of(id, own), was.of(id, theirs ?? {})]
    const { temperature, downfall } = changed(own['minecraft:climate'] ?? {}, theirs?.['minecraft:climate'])
    const file = {
      ...(temperature !== undefined && { temperature }),
      ...(downfall !== undefined && { downfall, has_precipitation: downfall > 0 }),
      ...Object.fromEntries(['effects', 'attributes'].map(what => [what, changed(a[what], b[what])]).filter(([, made]) => Object.keys(made).length)),
    }
    const more = Object.keys(changed(own, theirs)).filter(name => !['minecraft:climate', 'minecraft:tags'].includes(name))
    if (more.length) addon.note(`${short(id)} keeps the ground and the shape it has in the game: of what the add-on changes in it only the climate is taken (not ${more.join(', ')})`)
    if (!Object.keys(file).length) return []
    return allNamed(id).map(java => ({ path: `minecraft/worldgen/biome/${short(java)}.json`, contents: JSON.stringify({ 'flint:like': java, 'flint:bedrock': {}, ...file }) }))
  })
}

// ----- who lives there -----

const farm = [['sheep', 12], ['pig', 10], ['chicken', 10], ['cow', 8]].map(([type, weight]) => ({ type: `minecraft:${type}`, count: 4, weight }))
const villages = { default: 'plains', desert: 'desert', ice: 'snowy', savanna: 'savanna', taiga: 'taiga' }

/**
 * The add-on's biomes: their `files` in a data pack, the `tags` they get, and what each is called on Bedrock by its id here (`ids`).
 * To be asked before anything that goes by biomes: they are among those of the game from here on.
 */
export function ownBiomes(addon, names, states, sounds) {
  const all = addon.all(addon.behaviours, 'biomes').flatMap(([path, file]) => {
    const { identifier } = file['minecraft:biome']?.description ?? {}
    return identifier && !javaNamed(identifier) ? [[path, file['minecraft:biome']]] : []
  })
  const [files, tags, ids] = [[], new Map(), new Map()]
  if (!all.length) return { files, tags: [], ids }
  const looks = new Looks(addon, sounds)
  const tagged = (tag, id) => tags.set(tag, [...(tags.get(tag) ?? []), id])
  const block = of => {
    const [name, given] = typeof of === 'string' ? [of] : [of?.name ?? '', of?.states]
    const flints = names.own.get(name.toLowerCase())
    if (!flints && /^(?!minecraft:).*:/.test(name)) throw new Error(`there is no block ${name}`)
    return flints ? { name: ownBlock(flints, states.get(name.toLowerCase()), given) } : { name, ...(given && { states: given }) }
  }
  for (const [path, { description, components = {} }] of all) {
    addon.try(path, () => {
      const theirs = description.identifier.toLowerCase()
      const name = names.nameOf(theirs)
      const id = `${names.id}:${name}`
      const words = list(components['minecraft:tags']?.tags).map(tag => String(tag).toLowerCase())
      const takes = list(components['minecraft:replace_biomes']?.replacements).flatMap(({ dimension = 'minecraft:overworld', targets, amount = 0, noise_frequency_scale: often = 1 }) => {
        const from = [...new Set(list(targets).map(target => javaNamed(String(target).toLowerCase())).filter(Boolean))]
        return from.length ? [{ dimension: dimensionOf(dimension), from, share: shareOf(Math.min(1, Math.max(0, amount))), size: Math.min(10_000, Math.max(16, Math.round(patch / (often || 1)))) }] : []
      })
      if (!takes.length) throw new Error('it is nowhere: it takes no land from any biome that there is (minecraft:replace_biomes)')
      const nether = takes.every(({ dimension }) => dimension === 'minecraft:the_nether')
      const like = likeOf(words, takes.flatMap(({ from }) => from), nether)
      const { temperature = 0.5, downfall = 0.5 } = components['minecraft:climate'] ?? {}
      const { effects, attributes, ...bedrock } = looks.of(theirs, components)
      const lives = {}
      if (!nether) {
        if (!words.includes('monster')) lives.monster = []
        if (!words.includes('animal')) lives.creature = []
        else if (like.bare) lives.creature = farm
      }
      if (Object.keys(lives).length) attributes['minecraft:gameplay/natural_mob_spawns'] = { argument: { spawns_by_category: lives } }
      const ground = new Ground(names.id, `ground/${name}`, block)
      const rule = ground.of(components, nether)
      files.push(...ground.files, {
        path: `${names.id}/worldgen/biome/${name}.json`,
        contents: JSON.stringify({
          'flint:like': like.bare ? { biome: like.biome, without: like.bare } : like.biome,
          'flint:land': { takes, ...(rule && { ground: rule }) },
          temperature, downfall, has_precipitation: !nether && downfall > 0, effects, attributes, ...bedrock,
        }),
      })
      ids.set(id, theirs)
      joins(id, theirs, words)
      const dimensions = new Set(takes.map(({ dimension }) => dimension))
      if (dimensions.has('minecraft:overworld')) {
        for (const tag of ['is_overworld', 'has_structure/trial_chambers', words.includes('surface_mineshaft') ? 'has_structure/mineshaft_mesa' : 'has_structure/mineshaft', 'has_structure/ruined_portal_standard']) tagged(tag, id)
        const village = villages[String(components['minecraft:village_type']?.type ?? '')]
        if (village) tagged(`has_structure/village_${village}`, id)
        if (words.includes('spawns_slimes_on_surface')) tagged('allows_surface_slime_spawns', id)
        if (words.includes('has_structure_trail_ruins')) tagged('has_structure/trail_ruins', id)
      }
      if (dimensions.has('minecraft:the_nether')) tagged('is_nether', id)
      for (const kind of ['cold', 'warm']) if (words.includes(`spawns_${kind}_variant_farm_animals`)) tagged(`spawns_${kind}_variant_farm_animals`, id)
    })
  }
  return { files, tags: [...tags].map(([tag, members]) => ({ kind: 'biome', tag: `minecraft:${tag}`, members })), ids }
}
