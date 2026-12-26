// The world and its dimensions.
import * as clock from 'flint:script/clock'
import { server } from '../../../sdk/server.js'
import { Block, BlockPermutation, ListBlockVolume, blockAt, passes } from './blocks.js'
import { capital, cell, dimensionId, dimensionOf, full, keeps, lacks, number, own, place, shelf, short, textOf } from './core.js'
import { biomeNamed, tagsOf } from '../biomes.js'
import { runAs, tableOf } from './commands.js'
import { blockInSight, entitiesIn, entitiesInSight, entityFrom, fits } from './entities.js'
import { blockOf, entityOf, soundOf } from './ids.js'
import { flintsItem, stackOf } from './items.js'
import { particleAt } from './particles.js'
import { Player } from './players.js'
import { scoreboard } from './scores.js'
import { structures } from './buildings.js'
import { afterwards, tellSoon } from './signals.js'
import { trigger } from './triggers.js'

const all = new Map()
/** The dimension that Flint names so. */
export function dimensionAt(flint) {
  const key = typeof flint === 'string' ? flint : flint.val
  if (!all.has(key)) all.set(key, new Dimension(flint))
  return all.get(key)
}

const biomes = {
  badlands: 'mesa', eroded_badlands: 'mesa_bryce', wooded_badlands: 'mesa_plateau_stone', dark_forest: 'roofed_forest', end_barrens: 'the_end', end_highlands: 'the_end', end_midlands: 'the_end', small_end_islands: 'the_end', ice_spikes: 'ice_plains_spikes',
  mushroom_fields: 'mushroom_island', nether_wastes: 'hell', old_growth_birch_forest: 'birch_forest_mutated', old_growth_pine_taiga: 'mega_taiga', old_growth_spruce_taiga: 'redwood_taiga_mutated', snowy_beach: 'cold_beach', snowy_plains: 'ice_plains',
  snowy_taiga: 'cold_taiga', soul_sand_valley: 'soulsand_valley', sparse_jungle: 'jungle_edge', stony_shore: 'stone_beach', swamp: 'swampland', windswept_forest: 'extreme_hills_plus_trees', windswept_gravelly_hills: 'extreme_hills_mutated',
  windswept_hills: 'extreme_hills', windswept_savanna: 'savanna_mutated',
}
export const biomeId = java => `minecraft:${biomes[short(java)] ?? short(java)}`
class BiomeType {
  constructor(java) {
    this.java = java
    this.id = own.biomes?.get(java) ?? (java.startsWith('minecraft:') ? biomeId(java) : java)
  }
  getTags() {
    const known = tagsOf(this.java)
    return known.length ? known : server.tags('biome').filter(tag => server.hasTag('biome', this.java, tag)).map(short)
  }
  hasTags(tags) {
    return tags.every(tag => this.getTags().includes(tag))
  }
}

/** The corners of a volume, as Flint has them. */
const corners = (dimension, volume) => [cell(dimension, volume.getMin?.() ?? volume.from), cell(dimension, volume.getMax?.() ?? volume.to)]
const permutationOf = block => (block instanceof BlockPermutation ? block : BlockPermutation.resolve(typeof block === 'string' ? block : block.id))
const weathers = { clear: 'Clear', rain: 'Rain', thunder: 'Thunder' }

export class Dimension {
  constructor(flint) {
    this.flint = flint
  }
  get id() {
    return dimensionId(this.flint)
  }
  get localizationKey() {
    return `dimension.dimensionName${{ overworld: 0, nether: 1, 'the-end': 2 }[this.flint] ?? 0}`
  }
  get about() {
    return (this.said ??= server.dimensions().find(one => dimensionId(one.dimension) === this.id))
  }
  get heightRange() {
    return { min: this.about.lowest, max: this.about.highest + 1 }
  }

  // ----- blocks -----
  getBlock(at) {
    const { min, max } = this.heightRange
    if (!(at.y >= min && at.y < max)) return undefined
    const block = blockAt(this.flint, at)
    return block.isThere ? block : undefined
  }
  setBlockType(at, type) {
    this.setBlockPermutation(at, permutationOf(type))
  }
  setBlockPermutation(at, permutation) {
    server.setBlock(cell(this.flint, at), permutation.java)
  }
  fillBlocks(volume, block, { blockFilter } = {}) {
    // (Version 1 had two corners before the block.)
    const old = arguments.length > 2 && volume.x !== undefined && block.x !== undefined
    const [box, what, filter] = old ? [{ from: volume, to: block }, arguments[2], arguments[3]?.blockFilter] : [volume, block, blockFilter]
    const java = permutationOf(what).java
    if (!filter && !(box instanceof ListBlockVolume)) {
      const [from, to] = corners(this.flint, old ? orderly(box) : box)
      const count = server.fillBlocks(from, to, java)
      return old ? count : { getCapacity: () => count, getBlockLocationIterator: () => box.getBlockLocationIterator() }
    }
    const places = this.places(box, filter)
    for (const at of places) server.setBlock(cell(this.flint, at), java)
    return old ? places.length : new ListBlockVolume(places)
  }
  /** Where in a volume there are blocks that a filter lets through. */
  places(volume, filter = {}) {
    if (volume instanceof ListBlockVolume) return [...volume.getBlockLocationIterator()].filter(at => passes(blockAt(this.flint, at).permutation, filter))
    const [from, to] = corners(this.flint, volume.getMin ? volume : orderly(volume))
    const { width, depth, palette, blocks } = server.readBlocks(from, to)
    const fine = palette.map(java => java !== '' && passes(BlockPermutation.of(java), filter))
    const found = []
    for (let i = 0; i < blocks.length; i++) {
      if (!fine[blocks[i]]) continue
      const [x, z, y] = [i % width, Math.floor(i / width) % depth, Math.floor(i / (width * depth))]
      found.push({ x: from.x + x, y: from.y + y, z: from.z + z })
    }
    return found
  }
  getBlocks(volume, filter) {
    return new ListBlockVolume(this.places(volume, filter))
  }
  containsBlock(volume, filter) {
    return this.places(volume, filter).length > 0
  }
  cloneBlocks(from, to, at) {
    const area = server.readBlocks(cell(this.flint, from), cell(this.flint, to))
    server.setBlocks(cell(this.flint, at), area, { turn: 'none', mirror: 'none', updates: true })
  }
  getTopmostBlock({ x, z }, least = -Infinity) {
    const y = server.highestBlock(this.flint, Math.floor(x), Math.floor(z))
    return y === undefined || y < least ? undefined : this.getBlock({ x, y, z })
  }
  getBlockAbove(at, options) {
    return this.nextBlock(at, 1, options)
  }
  getBlockBelow(at, options) {
    return this.nextBlock(at, -1, options)
  }
  nextBlock(at, way, { maxDistance = 384, includeLiquidBlocks = false, includePassableBlocks = false, ...filter } = {}) {
    for (let i = 1; i <= maxDistance; i++) {
      const block = this.getBlock({ ...at, y: at.y + way * i })
      if (!block) return undefined
      if (block.isAir || !passes(block.permutation, filter)) continue
      if (block.isSolid || includePassableBlocks || (includeLiquidBlocks && block.isLiquid)) return block
    }
    return undefined
  }
  getBlockFromRay(at, along, options) {
    return blockInSight(place(this.flint, at), along, options)
  }
  isChunkLoaded(at) {
    return server.isLoaded(cell(this.flint, at))
  }
  getLightLevel(at) {
    return server.light(cell(this.flint, at))?.now ?? 0
  }
  getSkyLightLevel(at) {
    return server.light(cell(this.flint, at))?.sky ?? 0
  }
  getBiome(at) {
    return new BiomeType(server.biome(cell(this.flint, at)))
  }
  calculateClosestBiomeFromSeed(at, what, { boundingSize: size } = {}) {
    const java = biomeNamed(what.id ?? what)
    if (!java) throw new Error(`there is no biome ${what.id ?? what}`)
    let line
    try {
      line = server.runQuietly(`execute in ${dimensionId(this.flint).replace(':nether', ':the_nether')} positioned ${at.x} ${at.y} ${at.z} run locate biome ${java}`).join(' ')
    } catch {
      return undefined
    }
    const [x, y, z] = line.match(/\[(-?\d+), (-?\d+), (-?\d+)\]/).slice(1).map(Number)
    const near = !size || ['x', 'y', 'z'].every((axis, i) => Math.abs([x, y, z][i] - at[axis]) <= size[axis] / 2)
    return near ? { x, y, z } : undefined
  }
  findClosestBiome(at, what, options) {
    return this.calculateClosestBiomeFromSeed(at, what, options)
  }
  /** `kind`: `feature`, or `featurerule`, which looks for places in all of the chunk. */
  puts(kind, name, at, shouldThrow) {
    try {
      const found = own.features[kind](name)
      if (!found) throw new Error(`there is no ${kind} ${name}`)
      server.placeFeature(found, cell(this.flint, at))
      return true
    } catch (error) {
      if (shouldThrow) throw error
      return false
    }
  }
  placeFeature(name, at, shouldThrow = false) {
    return this.puts('feature', name, at, shouldThrow)
  }
  placeFeatureRule(name, at, shouldThrow = false) {
    return this.puts('featurerule', name, at, shouldThrow)
  }

  // ----- who and what is there -----
  getEntities(options) {
    return entitiesIn(this.flint, options)
  }
  getEntitiesAtBlockLocation(at) {
    const { x, y, z } = cell(this.flint, at)
    return entitiesIn(this.flint, { location: { x: x + 0.5, y: y + 0.5, z: z + 0.5 }, maxDistance: 2 }).filter(({ location }) => Math.floor(location.x) === x && Math.floor(location.y) === y && Math.floor(location.z) === z)
  }
  getEntitiesFromRay(at, along, options) {
    return entitiesInSight(place(this.flint, at), along, options)
  }
  getPlayers(options) {
    return playersFor(options).filter(player => player.dimension === this)
  }
  spawnEntity(type, at, { spawnEvent, initialRotation = 0 } = {}) {
    const [, id, event = spawnEvent] = /^([^<]*)(?:<([^>]*)>)?$/.exec(typeof type === 'string' ? type : type.id) ?? []
    if (!id) throw new Error(`Invalid entity identifier '${type}'.`)
    const where = place(this.flint, at, { yaw: initialRotation })
    if (/^(minecraft:)?lightning_bolt$/.test(id)) server.strikeLightning(where, false)
    const thrown = own.projectiles.get(id)
    const made = /^(minecraft:)?lightning_bolt$/.test(id) ? server.entitiesNear(where, 1).find(one => one.kind === 'minecraft:lightning_bolt') : server.getEntity(server.spawnEntity(thrown ? 'minecraft:snowball' : entityOf(id), where, thrown?.data))
    const entity = entityFrom(made)
    if (!entity) throw new Error(`${id} was not put into the world`)
    if (thrown) own.called.set(made.id, full(id))
    if (event && event !== 'minecraft:entity_spawned') trigger(entity, event)
    tellSoon('entitySpawn', () => ({ entity, cause: 'Spawned' }))
    return entity
  }
  spawnItem(stack, at) {
    const entity = entityFrom(server.getEntity(server.dropItem(flintsItem(stack), place(this.flint, at))))
    tellSoon('entitySpawn', () => ({ entity, cause: 'Spawned' }))
    return entity
  }
  spawnXp(at, amount) {
    server.spawnEntity('minecraft:experience_orb', place(this.flint, at), `{Value:${Math.max(1, Math.round(amount))}s}`)
  }

  // ----- what happens there -----
  spawnParticle(name, at, variables) {
    particleAt(name, this.flint, at, variables)
  }
  playSound(sound, at, { volume = 1, pitch = 1 } = {}) {
    const id = soundOf(String(sound?.id ?? sound))
    if (id) server.playSound(id, place(this.flint, at), number(volume, 1), number(pitch, 1), undefined)
    return { stop() {} }
  }
  createExplosion(at, radius, { breaksBlocks = true, causesFire = false, source } = {}) {
    server.explode(place(this.flint, at), radius, causesFire, breaksBlocks)
    tellSoon('explosion', () => ({ dimension: this, source, getImpactedBlocks: () => [] }))
    return true
  }
  getWeather() {
    return weathers[server.getWeather()]
  }
  setWeather(weather, ticks) {
    server.setWeather(String(weather).toLowerCase(), ticks)
  }
  runCommand(line) {
    return runAs(this, line)
  }
  async runCommandAsync(line) {
    return runAs(this, line)
  }
  toString() {
    return `[object Dimension: ${this.id}]`
  }
}

/** `{ from, to }` with its corners in order. */
const orderly = ({ from, to }) => {
  const [low, high] = [Math.min, Math.max].map(pick => ({ x: pick(from.x, to.x), y: pick(from.y, to.y), z: pick(from.z, to.z) }))
  return { from: low, to: high }
}

const playersFor = options => {
  const everybody = server.onlinePlayers().map(entityFrom)
  if (!options) return everybody
  const { closest, farthest, location = { x: 0, y: 0, z: 0 } } = options
  const found = everybody.filter(player => fits(player, options))
  if (closest === undefined && farthest === undefined) return found
  const far = one => Math.hypot(one.location.x - location.x, one.location.y - location.y, one.location.z - location.z)
  const near = found.map(one => [far(one), one]).sort(([a], [b]) => a - b).map(([, one]) => one)
  return farthest !== undefined ? near.reverse().slice(0, farthest) : near.slice(0, closest)
}

// ----- game rules -----

const rules = {
  commandBlockOutput: 'command_block_output', commandBlocksEnabled: 'command_blocks_work', doDayLightCycle: 'advance_time', doEntityDrops: 'entity_drops', doFireTick: 'fire_spread_radius_around_player', doImmediateRespawn: 'immediate_respawn', doInsomnia: 'spawn_phantoms',
  doLimitedCrafting: 'limited_crafting', doMobLoot: 'mob_drops', doMobSpawning: 'spawn_mobs', doTileDrops: 'block_drops', doWeatherCycle: 'advance_weather', drowningDamage: 'drowning_damage', fallDamage: 'fall_damage', fireDamage: 'fire_damage', freezeDamage: 'freeze_damage',
  functionCommandLimit: 'max_command_sequence_length', keepInventory: 'keep_inventory', maxCommandChainLength: 'max_command_sequence_length', mobGriefing: 'mob_griefing', naturalRegeneration: 'natural_health_regeneration', playersSleepingPercentage: 'players_sleeping_percentage',
  projectilesCanBreakBlocks: 'projectiles_can_break_blocks', pvp: 'pvp', randomTickSpeed: 'random_tick_speed', sendCommandFeedback: 'send_command_feedback', showDeathMessages: 'show_death_messages', spawnRadius: 'respawn_radius', tntExplodes: 'tnt_explodes', tntExplosionDropDecay: 'tnt_explosion_drop_decay',
}
/** What Java calls a rule of Bedrock's, however its letters are: `domobspawning`. */
export const ruleOf = name => Object.entries(rules).find(([theirs]) => theirs.toLowerCase() === String(name).toLowerCase())?.[1]
export const ruleId = java => Object.entries(rules).find(([, name]) => name === java)?.[0]
const usual = { recipesUnlock: true, respawnBlocksExplode: true, showBorderEffect: true, showCoordinates: false, showDaysPlayed: false, showRecipeMessages: true, showTags: true }
const FIRE = 'fire_spread_radius_around_player'
/** Its value as scripts have it: true, or 3. */
export const ruleValue = (java, text) => (java === FIRE ? Number(text) !== 0 : /^-?\d+$/.test(text) ? Number(text) : text === 'true')
export const ruleText = (java, value) => (java === FIRE ? (value ? '128' : '0') : String(value))
const gameRules = {}
for (const [name, java] of Object.entries(rules)) {
  Object.defineProperty(gameRules, name, { enumerable: true, get: () => ruleValue(java, server.gameRule(java) ?? 'false'), set: value => server.setGameRule(java, ruleText(java, value)) })
}
for (const [name, value] of Object.entries(usual)) Object.defineProperty(gameRules, name, { enumerable: true, get: () => value, set: () => lacks(`the game rule ${name}`) })

// ----- the world -----

const difficulties = ['Peaceful', 'Easy', 'Normal', 'Hard']
// (Scripts count days since the world began; Flint tells the time of a day.)
const day = () => Math.floor(Number(clock.now()) / 24000)

export class World {
  afterEvents = afterwards
  beforeEvents = {}
  scoreboard = scoreboard
  gameRules = gameRules
  structureManager = structures
  get isHardcore() {
    return server.serverSetting('hardcore') === 'true'
  }
  get seed() {
    return String(server.getServerInfo().seed)
  }
  get tickingAreaManager() {
    lacks('ticking areas')
    return { chunkCount: 0, maxChunkCount: 0, createTickingArea: async () => {}, getAllTickingAreas: () => [], getTickingArea: () => undefined, hasCapacity: () => false, hasTickingArea: () => false, removeAllTickingAreas() {}, removeTickingArea() {} }
  }
  getDimension(id) {
    const found = dimensionOf(typeof id === 'string' ? id : id.id)
    if (found === undefined) throw new Error(`Failed to find dimension '${id}'.`)
    return dimensionAt(found)
  }
  getAllPlayers() {
    return playersFor()
  }
  getPlayers(options) {
    return playersFor(options)
  }
  getEntity(id) {
    return entityFrom(server.playerByUuid(id) ?? server.entityByUuid(id))
  }
  sendMessage(message) {
    // (Each reads it in their language.)
    for (const player of playersFor()) server.sendMessage(player.flint, textOf(message, player))
  }
  getTimeOfDay() {
    return server.timeOfDay() % 24000
  }
  setTimeOfDay(time) {
    server.setTimeOfDay(((time % 24000) + 24000) % 24000)
  }
  getAbsoluteTime() {
    return Number(clock.now())
  }
  setAbsoluteTime(time) {
    clock.set(BigInt(Math.max(0, Math.round(time))))
  }
  getDay() {
    return day()
  }
  getMoonPhase() {
    return day() % 8
  }
  getDifficulty() {
    const name = String(server.serverSetting('difficulty') ?? 'normal')
    return difficulties.find(one => one.toLowerCase() === name) ?? 'Normal'
  }
  setDifficulty(difficulty) {
    server.runQuietly(`difficulty ${String(difficulty).toLowerCase()}`)
  }
  getDefaultSpawnLocation() {
    const { x, y, z } = server.spawnLocation()
    return { x: Math.floor(x), y: Math.floor(y), z: Math.floor(z) }
  }
  setDefaultSpawnLocation(at) {
    server.setSpawnLocation(place('overworld', at))
  }
  playSound(sound, at, options) {
    return dimensionAt('overworld').playSound(sound, at, options)
  }
  playMusic(track, options) {
    for (const player of playersFor()) player.playMusic(track, options)
  }
  queueMusic(track, options) {
    this.playMusic(track, options)
  }
  stopMusic() {
    for (const player of playersFor()) player.stopMusic()
  }
  getPackSettings() {
    return {}
  }
  /** (What scripts draw into the world to see what they do: nobody else needs it.) */
  get primitiveShapesManager() {
    lacks('primitiveShapesManager')
    return { maxShapes: 0, addText() {}, removeText() {}, removeAll() {}, getShapes: () => [] }
  }
  getLootTableManager() {
    return loot
  }
}
keeps(World, () => shelf('world '))
export const world = new World()

/** `loot_tables/chests/simple_dungeon.json` and the like: rolled where the world begins. */
const loot = {
  getLootTable: path => ({ path }),
  generateLootFromTable({ path }) {
    const table = tableOf(path)
    return server.lootTables().includes(table) ? server.rollLoot(table, server.spawnLocation(), undefined, 0).map(stackOf) : undefined
  },
  generateLootFromBlock: block => loot.generateLootFromBlockPermutation(block.permutation),
  generateLootFromBlockType: type => loot.generateLootFromBlockPermutation(BlockPermutation.resolve(type.id)),
  generateLootFromBlockPermutation(permutation) {
    const [namespace, name] = permutation.java.replace(/\[.*/, '').split(':')
    const table = `${namespace}:blocks/${name}`
    return server.lootTables().includes(table) ? server.rollLoot(table, server.spawnLocation(), undefined, 0).map(stackOf) : undefined
  },
  generateLootFromEntity: entity => loot.generateLootFromEntityType({ id: entity.typeId }),
  generateLootFromEntityType({ id }) {
    const [namespace, name] = entityOf(id).split(':')
    const table = `${namespace}:entities/${name}`
    return server.lootTables().includes(table) ? server.rollLoot(table, server.spawnLocation(), undefined, 0).map(stackOf) : undefined
  },
}
export { Block, Player, blockOf, capital }
