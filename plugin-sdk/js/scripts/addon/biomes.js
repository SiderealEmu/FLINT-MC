// Where an add-on's things are: Bedrock's filters go by the names and tags its biomes have, and Flint's land has Java's biomes.

/** What Bedrock calls each of Java's biomes, and its tags there, as Mojang's server tells them to every player. */
const theirs = {
  badlands: 'mesa animal mesa monster overworld spawns_mesa_mobs spawns_warm_variant_farm_animals surface_mineshaft',
  bamboo_jungle: 'bamboo_jungle animal bamboo jungle monster overworld spawns_jungle_mobs spawns_warm_variant_farm_animals has_structure_abandoned_camp',
  basalt_deltas: 'basalt_deltas nether basalt_deltas spawn_many_magma_cubes spawn_ghast spawns_warm_variant_farm_animals',
  beach: 'beach beach monster overworld warm',
  birch_forest: 'birch_forest animal birch forest monster overworld bee_habitat has_structure_abandoned_camp',
  cherry_grove: 'cherry_grove mountains monster overworld cherry_grove bee_habitat has_structure_abandoned_camp',
  cold_ocean: 'cold_ocean cold monster ocean overworld spawns_cold_variant_farm_animals spawns_cold_variant_frogs fast_fishing high_seas',
  crimson_forest: 'crimson_forest nether netherwart_forest crimson_forest spawn_few_zombified_piglins spawn_piglin spawns_warm_variant_farm_animals',
  dappled_forest: 'dappled_forest animal dappled_forest monster forest overworld spawns_cold_variant_farm_animals has_structure_abandoned_camp',
  dark_forest: 'roofed_forest animal forest monster no_legacy_worldgen overworld roofed',
  deep_cold_ocean: 'deep_cold_ocean cold deep monster ocean overworld spawns_cold_variant_farm_animals spawns_cold_variant_frogs fast_fishing high_seas',
  deep_dark: 'deep_dark caves deep_dark overworld spawns_cold_variant_farm_animals spawns_cold_variant_frogs',
  deep_frozen_ocean: 'deep_frozen_ocean deep frozen monster ocean overworld spawns_cold_variant_farm_animals spawns_cold_variant_frogs spawns_polar_bears_on_alternate_blocks fast_fishing high_seas',
  deep_lukewarm_ocean: 'deep_lukewarm_ocean deep lukewarm monster ocean overworld spawns_warm_variant_farm_animals fast_fishing high_seas temperate_ocean',
  deep_ocean: 'deep_ocean deep monster ocean overworld spawns_warm_variant_farm_animals fast_fishing high_seas',
  desert: 'desert desert monster overworld spawns_gold_rabbits spawns_warm_variant_farm_animals spawns_warm_variant_frogs',
  dripstone_caves: 'dripstone_caves caves overworld dripstone_caves monster',
  end_barrens: 'the_end the_end spawns_cold_variant_farm_animals spawns_cold_variant_frogs',
  end_highlands: 'the_end the_end spawns_cold_variant_farm_animals spawns_cold_variant_frogs',
  end_midlands: 'the_end the_end spawns_cold_variant_farm_animals spawns_cold_variant_frogs',
  eroded_badlands: 'mesa_bryce animal mesa monster mutated overworld spawns_mesa_mobs spawns_warm_variant_farm_animals surface_mineshaft',
  flower_forest: 'flower_forest animal flower_forest monster mutated overworld bee_habitat has_structure_abandoned_camp',
  forest: 'forest animal forest monster overworld bee_habitat has_structure_abandoned_camp oak_forest',
  frozen_ocean: 'frozen_ocean frozen monster ocean overworld spawns_polar_bears_on_alternate_blocks spawns_cold_variant_farm_animals spawns_cold_variant_frogs spawns_snow_foxes spawns_white_rabbits fast_fishing high_seas',
  frozen_peaks: 'frozen_peaks mountains monster overworld frozen frozen_peaks spawns_cold_variant_farm_animals spawns_cold_variant_frogs spawns_snow_foxes spawns_white_rabbits',
  frozen_river: 'frozen_river frozen overworld river spawns_cold_variant_farm_animals spawns_cold_variant_frogs spawns_river_mobs spawns_snow_foxes spawns_white_rabbits',
  grove: 'grove mountains cold monster overworld grove spawns_cold_variant_farm_animals spawns_cold_variant_frogs spawns_snow_foxes spawns_white_rabbits',
  ice_caves: 'ice_caves caves ice_caves frozen overworld monster spawns_cold_variant_farm_animals spawns_cold_variant_frogs no_dirt no_granite hosted_ores intrusive_deposits no_glow_lichen',
  ice_spikes: 'ice_plains_spikes frozen ice_plains monster mutated overworld spawns_cold_variant_farm_animals spawns_cold_variant_frogs spawns_white_rabbits',
  jagged_peaks: 'jagged_peaks mountains monster overworld frozen jagged_peaks spawns_cold_variant_farm_animals spawns_cold_variant_frogs spawns_snow_foxes spawns_white_rabbits',
  jungle: 'jungle animal has_structure_trail_ruins jungle monster overworld rare spawns_jungle_mobs spawns_warm_variant_farm_animals',
  lukewarm_ocean: 'lukewarm_ocean lukewarm monster ocean overworld spawns_warm_variant_farm_animals fast_fishing high_seas temperate_ocean',
  lush_caves: 'lush_caves caves lush_caves overworld monster spawns_tropical_fish_at_any_height',
  mangrove_swamp: 'mangrove_swamp mangrove_swamp overworld monster spawns_slimes_on_surface spawns_warm_variant_farm_animals spawns_warm_variant_frogs slime',
  meadow: 'meadow mountains monster overworld meadow bee_habitat has_structure_abandoned_camp',
  mushroom_fields: 'mushroom_island mooshroom_island overworld spawns_without_patrols',
  nether_wastes: 'hell nether nether_wastes spawn_endermen spawn_few_piglins spawn_ghast spawn_magma_cubes spawns_nether_mobs spawn_zombified_piglin spawns_warm_variant_farm_animals',
  ocean: 'ocean monster ocean overworld fast_fishing high_seas',
  old_growth_birch_forest: 'birch_forest_mutated animal birch forest monster mutated bee_habitat overworld_generation has_structure_trail_ruins has_structure_abandoned_camp',
  old_growth_pine_taiga: 'mega_taiga animal forest mega monster overworld rare taiga has_structure_trail_ruins spawns_cold_variant_farm_animals has_structure_abandoned_camp',
  old_growth_spruce_taiga: 'redwood_taiga_mutated animal forest mega monster mutated overworld taiga has_structure_trail_ruins spawns_cold_variant_farm_animals has_structure_abandoned_camp',
  pale_garden: 'pale_garden monster overworld pale_garden has_structure_abandoned_camp',
  plains: 'plains animal monster overworld plains bee_habitat',
  river: 'river overworld spawns_more_frequent_drowned spawns_reduced_water_ambient_mobs spawns_river_mobs river',
  savanna: 'savanna animal monster overworld savanna spawns_savanna_mobs spawns_warm_variant_farm_animals has_structure_abandoned_camp',
  savanna_plateau: 'savanna_plateau animal monster overworld plateau savanna spawns_savanna_mobs spawns_warm_variant_farm_animals',
  small_end_islands: 'the_end the_end spawns_cold_variant_farm_animals spawns_cold_variant_frogs',
  snowy_beach: 'cold_beach beach cold monster overworld spawns_cold_variant_farm_animals spawns_cold_variant_frogs spawns_snow_foxes spawns_white_rabbits',
  snowy_plains: 'ice_plains frozen ice ice_plains overworld spawns_cold_variant_farm_animals spawns_cold_variant_frogs spawns_snow_foxes spawns_white_rabbits',
  snowy_slopes: 'snowy_slopes mountains monster overworld frozen spawns_cold_variant_frogs spawns_snow_foxes spawns_white_rabbits snowy_slopes spawns_cold_variant_farm_animals',
  snowy_taiga: 'cold_taiga animal cold forest monster overworld taiga has_structure_trail_ruins spawns_cold_variant_farm_animals spawns_cold_variant_frogs has_structure_abandoned_camp',
  soul_sand_valley: 'soulsand_valley nether soulsand_valley spawn_ghast spawn_endermen spawns_warm_variant_farm_animals',
  sparse_jungle: 'jungle_edge animal edge jungle monster overworld spawns_jungle_mobs spawns_warm_variant_farm_animals has_structure_abandoned_camp',
  stony_peaks: 'stony_peaks mountains monster overworld spawns_cold_variant_farm_animals spawns_cold_variant_frogs',
  stony_shore: 'stone_beach beach monster overworld stone',
  sulfur_caves: 'sulfur_caves caves sulfur_caves overworld monster',
  sunflower_plains: 'sunflower_plains animal monster mutated overworld plains bee_habitat',
  swamp: 'swampland animal monster overworld swamp spawns_slimes_on_surface slime swamp_water_huge_mushroom has_structure_abandoned_camp',
  taiga: 'taiga animal forest monster overworld taiga has_structure_trail_ruins spawns_cold_variant_farm_animals has_structure_abandoned_camp',
  the_end: 'the_end the_end spawns_cold_variant_farm_animals spawns_cold_variant_frogs',
  warm_ocean: 'warm_ocean monster ocean overworld warm spawns_warm_variant_farm_animals spawns_warm_variant_frogs fast_fishing high_seas temperate_ocean',
  warped_forest: 'warped_forest nether netherwart_forest warped_forest spawn_endermen spawns_warm_variant_farm_animals',
  windswept_forest: 'extreme_hills_plus_trees animal extreme_hills forest monster mountain overworld spawns_cold_variant_farm_animals spawns_cold_variant_frogs has_structure_abandoned_camp',
  windswept_gravelly_hills: 'extreme_hills_mutated animal extreme_hills monster mutated overworld spawns_cold_variant_farm_animals',
  windswept_hills: 'extreme_hills animal extreme_hills monster overworld spawns_cold_variant_farm_animals',
  windswept_savanna: 'savanna_mutated animal monster mutated overworld savanna spawns_savanna_mobs spawns_warm_variant_farm_animals',
  wooded_badlands: 'mesa_plateau_stone animal mesa monster overworld plateau rare stone spawns_mesa_mobs spawns_warm_variant_farm_animals surface_mineshaft has_structure_abandoned_camp',
}
const all = new Map(Object.entries(theirs).map(([java, words]) => [`minecraft:${java}`, new Set(words.split(' '))]))

const dimensions = { 'minecraft:overworld': 'overworld', 'minecraft:the_nether': 'nether', 'minecraft:the_end': 'the_end' }
const whole = { 'minecraft:overworld': '#minecraft:is_overworld', 'minecraft:the_nether': '#minecraft:is_nether', 'minecraft:the_end': '#minecraft:is_end' }
const is = (words, tag) => words.has(tag) || (tag === 'overworld' && words.has('overworld_generation'))
/** Java's biomes of each dimension. */
const inDimension = Object.fromEntries(Object.entries(dimensions).map(([id, tag]) => [id, [...all.keys()].filter(biome => is(all.get(biome), tag))]))

const plain = name => String(name).toLowerCase().replace(/^minecraft:/, '')

/** Whether a biome with these words gets through a filter. What else a filter asks for (the light, the height) is no biome's fault. */
function passes(filter, words) {
  if (Array.isArray(filter)) return filter.every(one => passes(one, words))
  if (!filter || typeof filter !== 'object') return true
  const { any_of: any, all_of: every, none_of: none, test, operator, value } = filter
  const some = list => [list].flat().some(one => passes(one, words))
  if (any && !some(any)) return false
  if (every && !passes([every].flat(), words)) return false
  if (none && some(none)) return false
  if (test !== 'has_biome_tag' && test !== 'is_biome') return true
  const has = test === 'is_biome' ? words.values().next().value === plain(value) : is(words, plain(value))
  return has !== ['!=', 'not', '<>'].includes(operator)
}

/** The biomes that a filter of Bedrock's lets through, by dimension, as Java names them; those of a whole dimension by their tag. */
export function biomesByDimension(filter) {
  if (!filter || (Array.isArray(filter) && !filter.length)) return [['minecraft:overworld', [whole['minecraft:overworld']]]]
  return Object.entries(inDimension).flatMap(([dimension, biomes]) => {
    const fine = biomes.filter(biome => passes(filter, all.get(biome)))
    return fine.length ? [[dimension, fine.length === biomes.length ? [whole[dimension]] : fine]] : []
  })
}

/** The same in one list, which is empty if there is none. */
export const biomesOf = filter => biomesByDimension(filter).flatMap(([, biomes]) => biomes)

/** Java's biomes that have one of these tags of Bedrock's. */
export const biomesWith = tags => [...all].filter(([, words]) => tags.some(tag => is(words, plain(tag)))).map(([biome]) => biome)
