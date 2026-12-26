// Bedrock's names for Java's things, and the other way round: scripts know only the former.
import * as host from 'flint:script/source'
import { full, own, short } from './core.js'

/** Remembers what a function said to a text. */
function once(find) {
  const all = new Map()
  return key => {
    if (!all.has(key)) {
      if (all.size > 20000) all.clear()
      all.set(key, find(key))
    }
    return all.get(key)
  }
}

// ----- items -----

let mine
/** The add-on's own ids by those that Flint has for them. */
const ownIds = () => (mine ??= new Map([...own.addon.names.own, ...own.addon.names.mobs].map(([theirs, flints]) => [flints, theirs])))

/** Java's id for an item of Bedrock's; undefined: there is none. */
export const itemOf = id => own.addon.names.item(full(id)) ?? (id.includes(':') && !id.startsWith('minecraft:') && !own.addon.names.own.has(id) ? id : undefined)
export const itemId = once(java => ownIds().get(java) ?? (java.startsWith('minecraft:') ? host.bedrockItem(java) : undefined) ?? java)

// ----- blocks -----

export const parts = text => {
  const [name, states] = text.split('[')
  return [name, Object.fromEntries((states?.slice(0, -1).split(',') ?? []).map(one => one.split('=')))]
}

const compass = ['south', 'west', 'north', 'east']
const turned = (way, by) => compass[(((compass.indexOf(way) + by) % 4) + 4) % 4]
const across = { up: 'down', down: 'up' }
const axes = { x: 'east', y: 'up', z: 'north' }
const numbers = ['down', 'up', 'north', 'south', 'west', 'east']

/** The states of one of the add-on's own blocks, as Bedrock has them, from the properties it has here. */
function ownStates({ turnsBy, offset, shape, properties, traits }, given) {
  const states = {}
  // (Whoever looks south puts down one that looks north here, and on Bedrock south.)
  const front = given.facing && (across[given.facing] ?? turned(given.facing, 2 + offset))
  if (traits.includes('cardinal_direction')) states['minecraft:cardinal_direction'] = front && compass.includes(front) ? front : 'south'
  if (traits.includes('facing_direction')) states['minecraft:facing_direction'] = front ?? 'south'
  if (traits.includes('block_face')) states['minecraft:block_face'] = turnsBy === 'axis' ? axes[given.axis ?? 'y'] : 'up'
  if (traits.includes('vertical_half')) states['minecraft:vertical_half'] = shape === 'halves' && given.type === 'top' ? 'top' : 'bottom'
  for (const { state, property, values, names, kept } of properties) states[state] = kept ? values[0] : (values[names.indexOf(given[property])] ?? values[0])
  return states
}

function ownProperties({ turnsBy, offset, shape, properties }, states) {
  const given = {}
  const front = states['minecraft:cardinal_direction'] ?? states['minecraft:facing_direction']
  if (front && ['horizontal', 'facing'].includes(turnsBy)) given.facing = across[front] ?? turned(front, 2 - offset)
  if (turnsBy === 'axis') given.axis = Object.entries({ x: ['east', 'west'], y: ['up', 'down'], z: ['north', 'south'] }).find(([, faces]) => faces.includes(states['minecraft:block_face'] ?? 'up'))[0]
  if (shape === 'halves') given.type = states['minecraft:vertical_half'] === 'top' ? 'top' : 'bottom'
  for (const { state, property, values, names, kept } of properties) {
    const at = values.findIndex(value => value === states[state] || Number(value) === Number(states[state]))
    if (!kept && state in states && at >= 0) given[property] = names[at]
  }
  return given
}

const written = (name, given) => {
  const all = Object.entries(given).map(([key, value]) => `${key}=${value}`)
  return all.length ? `${name}[${all.join(',')}]` : name
}

/** `{ name, states }` as Bedrock has it, of a block as Flint says it: `minecraft:oak_log[axis=x]`. */
export const blockId = once(java => {
  const [name, given] = parts(java)
  const theirs = ownIds().get(name)
  if (theirs) return { name: theirs, states: ownStates(own.addon.states.get(theirs) ?? nothing, given) }
  const found = name.startsWith('minecraft:') ? host.bedrockBlock(java) : undefined
  return found ? { name: found[0], states: JSON.parse(found[1]) } : { name, states: given }
})
const nothing = { turnsBy: 'fixed', offset: 0, shape: 'cube', properties: [], traits: [] }
/** One of the add-on's own blocks as Flint has it, `how` its states are here (see `Blocks.states`): `cool:reeds[age=3]`. */
export const ownBlock = (flints, how, states) => (states ? written(flints, ownProperties(how ?? nothing, states)) : flints)

const javaBlock = once(key => {
  const at = key.indexOf(' ')
  return host.javaBlock(key.slice(0, at), key.slice(at + 1))
})
/** The other way; undefined: there is no such block. */
export function blockOf(name, states = {}) {
  const id = full(name).toLowerCase()
  const flints = own.addon.names.own.get(id)
  if (flints) return ownBlock(flints, own.addon.states.get(id), states)
  if (!id.startsWith('minecraft:')) return written(id, states)
  // The blocks are settled only after the plugins said what they bring, functions among it: their lines name the block as Bedrock
  // does, between two marks, and Flint sees to it as it loads them (`addons::blocks_named`).
  if (!own.running) return `\x01${id} ${JSON.stringify(states)}\x02`
  // (Where a block looks was a number once.)
  return javaBlock(`${id} ${JSON.stringify(states)}`)
}
export const faceOf = number => numbers[number]

// ----- mobs and other entities -----

const others = {
  zombified_piglin: 'zombie_pigman', evoker: 'evocation_illager', zombie_villager: 'zombie_villager_v2', villager: 'villager_v2', experience_orb: 'xp_orb', experience_bottle: 'xp_bottle',
  end_crystal: 'ender_crystal', fishing_bobber: 'fishing_hook', firework_rocket: 'fireworks_rocket', tropical_fish: 'tropicalfish', eye_of_ender: 'eye_of_ender_signal', trident: 'thrown_trident',
  evoker_fangs: 'evocation_fang', spectral_arrow: 'arrow', splash_potion: 'splash_potion', furnace_minecart: 'furnace_minecart', spawner_minecart: 'spawner_minecart',
}
const javas = { ...Object.fromEntries(Object.entries(others).map(([java, theirs]) => [theirs, java])), arrow: 'arrow', villager: 'villager', zombie_villager: 'zombie_villager', boat: 'oak_boat', chest_boat: 'oak_chest_boat' }

export const entityId = once(java => {
  const theirs = ownIds().get(java)
  if (theirs) return theirs
  const name = short(java)
  return java.startsWith('minecraft:') ? `minecraft:${others[name] ?? (/_(chest_)?(boat|raft)$/.test(name) ? (name.includes('chest') ? 'chest_boat' : 'boat') : name)}` : java
})
export function entityOf(id) {
  const plain = String(id).replace(/<.*/, '').toLowerCase()
  return own.addon.names.mobs.get(full(plain)) ?? (/^minecraft:|^[^:]*$/.test(plain) ? `minecraft:${javas[short(plain)] ?? short(plain)}` : plain)
}

// ----- effects, enchantments, sounds, particles -----

const swapped = all => Object.fromEntries(Object.entries(all).map(([a, b]) => [b, a]))
const effects = { village_hero: 'hero_of_the_village' }
const enchantments = { binding: 'binding_curse', vanishing: 'vanishing_curse' }
const [javaEffects, javaEnchantments] = [effects, enchantments].map(swapped)
export const effectOf = id => `minecraft:${effects[short(id)] ?? short(id)}`
export const effectId = java => javaEffects[short(java)] ?? short(java)
export const enchantmentOf = id => (id.includes(':') && !id.startsWith('minecraft:') ? id : `minecraft:${enchantments[short(id)] ?? short(id)}`)
export const enchantmentId = java => javaEnchantments[short(java)] ?? short(java)

/** What Flint calls a sound that a script plays; undefined: nobody has it. */
export const soundOf = once(id => own.addon.sounds?.id(id) ?? host.javaSound(id) ?? undefined)

const particles = {
  basic_flame_particle: 'flame', mobflame_single: 'flame', mobflame_emitter: 'flame', candle_flame_particle: 'small_flame', blue_flame_particle: 'soul_fire_flame', soul_particle: 'soul', basic_smoke_particle: 'smoke', water_evaporation_bucket_emitter: 'large_smoke',
  basic_crit_particle: 'crit', critical_hit_emitter: 'crit', magic_critical_hit_emitter: 'enchanted_hit', heart_particle: 'heart', villager_happy: 'happy_villager', crop_growth_emitter: 'happy_villager', crop_growth_area_emitter: 'happy_villager', bone_meal_particle: 'happy_villager',
  villager_angry: 'angry_villager', totem_particle: 'totem_of_undying', totem_manual: 'totem_of_undying', endrod: 'end_rod', lava_particle: 'lava', huge_explosion_emitter: 'explosion_emitter', large_explosion: 'explosion', huge_explosion_lab_misc_emitter: 'explosion_emitter', explosion_particle: 'poof',
  explosion_manual: 'explosion', cauldron_explosion_emitter: 'poof', knockback_roar_particle: 'poof', death_explosion_emitter: 'poof', evaporation_manual: 'poof', basic_portal_particle: 'portal', portal_directional: 'portal', mob_portal: 'portal', portal_reverse_particle: 'reverse_portal', dragon_breath_trail: 'dragon_breath', dragon_breath_fire: 'dragon_breath', dragon_breath_lingering: 'dragon_breath',
  dragon_death_explosion_emitter: 'explosion_emitter', enchanting_table_particle: 'enchant', redstone_wire_dust_particle: 'dust', redstone_ore_dust_particle: 'dust', redstone_repeater_dust_particle: 'dust', redstone_torch_dust_particle: 'dust', rising_red_dust_particle: 'dust', water_splash_particle: 'splash',
  water_splash_particle_manual: 'splash', water_wake_particle: 'fishing', basic_bubble_particle: 'bubble', basic_bubble_particle_manual: 'bubble', bubble_column_up_particle: 'bubble_column_up', bubble_column_down_particle: 'current_down', water_drip_particle: 'dripping_water', lava_drip_particle: 'dripping_lava', honey_drip_particle: 'dripping_honey', nectar_drip_particle: 'falling_nectar',
  conduit_particle: 'nautilus', conduit_attack_emitter: 'nautilus', campfire_smoke_particle: 'campfire_cosy_smoke', campfire_tall_smoke_particle: 'campfire_signal_smoke', snowflake_particle: 'snowflake', note_particle: 'note', wither_boss_invulnerable: 'witch', spell_splash: 'witch', mobspell_emitter: 'effect', instant_effect: 'instant_effect', arrow_spell_emitter: 'effect', splash_spell_emitter: 'effect', evoker_spell: 'witch', critical_hit: 'crit',
  sculk_soul_particle: 'sculk_soul', sculk_charge_pop_particle: 'sculk_charge_pop', sonic_explosion: 'sonic_boom', wax_particle: 'wax_on', electric_spark_particle: 'electric_spark', cherry_leaves_particle: 'cherry_leaves', spore_blossom_shower_particle: 'falling_spore_blossom', spore_blossom_ambient_particle: 'spore_blossom_air', sparkler_emitter: 'firework', ice_evaporation_emitter: 'cloud', falling_dust_sand_particle: 'white_ash', crimson_spore_particle: 'crimson_spore', warped_spore_particle: 'warped_spore', ash_particle: 'ash', white_ash_particle: 'white_ash', mycelium_dust_particle: 'mycelium', squid_ink_bubble: 'squid_ink', squid_flee_particle: 'squid_ink',
  ink_emitter: 'squid_ink', glow_particle: 'glow', llama_spit_smoke: 'spit', eyeofender_death_explode_particle: 'portal', breeze_wind_explosion_emitter: 'gust_emitter_small', wind_explosion_emitter: 'gust_emitter_large', wind_charged_emitter: 'small_gust', trial_spawner_detection: 'trial_spawner_detection', vault_connection_particle: 'vault_connection', stunned_emitter: 'crit', shulker_bullet: 'end_rod', dolphin_move_particle: 'dolphin', obsidian_glow_dust_particle: 'dripping_obsidian_tear', infested_emitter: 'infested', oozing_emitter: 'item_slime', weaving_emitter: 'item_cobweb', silverfish_grief_emitter: 'poof', camera_shoot_explosion: 'poof', misc_fire_vapor_particle: 'smoke', cauldron_bubble_particle: 'bubble_pop', cauldron_splash_particle: 'splash', falling_border_dust_particle: 'white_ash', guardian_attack_particle: 'bubble', guardian_water_move_particle: 'bubble', phantom_trail_particle: 'mycelium', enchanted_hit_particle: 'enchanted_hit',
}
/** Java's particle that looks most like one of Bedrock's. */
export const particleLike = id => {
  const name = short(id)
  return id.includes(':') && !id.startsWith('minecraft:') ? undefined : `minecraft:${particles[name] ?? name.replace(/_(particle|emitter|manual)$/, '')}`
}
/** The add-on's own particle, or Java's. */
export const particleOf = once(id => own.addon.particles?.get(id.toLowerCase()) ?? particleLike(id))
