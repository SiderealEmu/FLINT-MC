// Bedrock's own loot tables, by the names they have in Java's data pack.

const elsewhere = {
  'chests/buriedtreasure': 'chests/buried_treasure', 'chests/dispenser_trap': 'chests/jungle_temple_dispenser', 'chests/shipwreck': 'chests/shipwreck_map',
  'chests/shipwrecksupply': 'chests/shipwreck_supply', 'chests/shipwrecktreasure': 'chests/shipwreck_treasure',
  'entities/armadillo_brush': 'brush/armadillo', 'entities/bogged_shear': 'shearing/bogged', 'entities/brown_mooshroom_shear': 'shearing/mooshroom/brown',
  'entities/mooshroom_shear': 'shearing/mooshroom/red', 'entities/snow_golem_shear': 'shearing/snow_golem', 'entities/cat_gift': 'gameplay/cat_morning_gift',
  'entities/cold_ocean_ruins_brushable_block': 'archaeology/ocean_ruin_cold', 'entities/warm_ocean_ruins_brushable_block': 'archaeology/ocean_ruin_warm',
  'entities/evocation_illager': 'entities/evoker', 'entities/fish': 'entities/cod', 'entities/panda_sneeze': 'gameplay/panda_sneeze',
  'entities/piglin_barter': 'gameplay/piglin_bartering', 'entities/salmon_normal': 'entities/salmon', 'entities/sea_turtle': 'entities/turtle',
  'entities/snowman': 'entities/snow_golem', 'entities/tropicalfish': 'entities/tropical_fish', 'entities/vindication_illager': 'entities/vindicator',
  'entities/wither_boss': 'entities/wither', 'entities/zombie_pigman': 'entities/zombified_piglin', 'gameplay/entities/sniffer_seeds': 'gameplay/sniffer_digging',
}

/** Mobs that drop what another one does, on Bedrock: Java has a table for each of them. */
export const alsoOf = {
  'entities/horse': ['entities/donkey', 'entities/mule'], 'entities/llama': ['entities/trader_llama'], 'entities/piglin': ['entities/piglin_brute'],
  'entities/spider': ['entities/cave_spider'], 'entities/zombie': ['entities/husk', 'entities/zombie_villager'],
}

/** `loot_tables/chests/shipwrecksupply.json` -> `chests/shipwrecksupply` */
export const nameOf = path => path.replace(/^\.?\//, '').toLowerCase().replace(/^loot_tables\//, '').replace(/\.json$/, '')

/** What Java would call the table in this file: `chests/shipwreck_supply`. (Whether it has one is another matter.) */
export function javas(path) {
  const name = nameOf(path)
  return elsewhere[name] ?? name.replace(/^entities\/(.*)_brushable_block/, 'archaeology/$1')
}

/** What a table is asked for, as Java's files say it. */
export function kindOf(java) {
  const [folder, what] = java.split('/')
  const kinds = { archaeology: 'archaeology', blocks: 'block', brush: 'entity_interact', entities: 'entity', fishing: 'fishing', piglin_bartering: 'barter', shearing: 'shearing' }
  return `minecraft:${(folder === 'gameplay' ? (kinds[what] ?? 'gift') : kinds[folder]) ?? 'chest'}`
}
