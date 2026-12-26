// Bedrock's loot tables: as the lists of drops that blocks and mobs of plugins have, and as files of a data pack, for chests and scripts.
import * as host from 'flint:script/source'
import { alike } from './json.js'
import { molang } from './molang.js'
import { alsoOf, javas, kindOf } from './tables.js'

const range = (value, otherwise = 1) => {
  if (value === undefined) return [otherwise, otherwise]
  if (typeof value === 'number') return [value, value]
  const { min = otherwise, max = min } = Array.isArray(value) ? { min: value[0], max: value[1] } : value
  return [min, max]
}

export const pathOf = path => path.replace(/^\.?\//, '').toLowerCase()
/** A number of a data pack. */
export const told = (value, otherwise, of = Math.round) => {
  const [min, max] = range(value, otherwise).map(one => of(Number(one) || 0))
  return max > min ? { type: 'minecraft:uniform', min, max } : min
}

export const plain = (name = '') => name.replace(/^minecraft:/, '')

/** `["sharpness", { id: "mending", level: 1 }]` as Java has it. */
const enchantmentsOf = (some = []) =>
  Object.fromEntries([some].flat().map(one => {
    const { id, level } = typeof one === 'string' ? { id: one } : one
    const name = plain(id)
    return [`minecraft:${{ binding: 'binding_curse', vanishing: 'vanishing_curse' }[name] ?? name}`, told(level)]
  }))

const about = predicate => ({ type: 'minecraft:entity_properties', entity: 'this', predicate })
const colours = 'white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black'.split(' ')
const wools = () =>
  colours.map(colour => ({
    type: 'minecraft:loot_table',
    value: `minecraft:entities/sheep/${colour}`,
    condition: about({ 'minecraft:components': { 'minecraft:sheep/color': colour }, 'minecraft:type_specific/sheep': { sheared: false } }),
  }))
// Bedrock has a table for the size that drops something, Java one for all of them.
const sizes = {
  'entities/slime': about({ 'minecraft:type_specific/cube_mob': { size: 1 } }),
  'entities/magma_cube': about({ 'minecraft:type_specific/cube_mob': { size: { min: 2 } } }),
}

export class Loot {
  /** What Flint calls those that are files of a data pack now, by their paths, and the files. */
  made = new Map()
  files = []

  /** `mobs`: which of them say what a mob drops, wherever they lie. */
  constructor(addon, names, mobs = []) {
    this.addon = addon
    this.names = names
    this.mobs = new Set(mobs.map(pathOf))
    this.tables = new Map(addon.all(addon.behaviours, 'loot_tables').map(([path, table]) => [path.toLowerCase(), table]))
  }

  /** What Flint calls the table in this file: `cool:addon/chests/hut`, or one of the game's. Undefined: there is none. */
  named(path, killed) {
    const key = pathOf(path)
    if (!this.tables.has(key)) return this.game(key)
    if (!this.made.has(key)) {
      // (Until it is done, whoever names it goes round in a circle.)
      this.made.set(key, undefined)
      const name = `addon/${key.replace(/^loot_tables\//, '').replace(/\.json$/, '').replace(/[^a-z0-9_./-]/g, '_')}`
      const kind = killed || this.mobs.has(key) ? 'minecraft:entity' : kindOf(javas(key))
      const pools = (this.tables.get(key).pools ?? []).flatMap(pool => this.pool(pool, path, kind === 'minecraft:entity'))
      this.file(`${this.names.id}/loot_table/${name}`, { type: kind, pools })
      this.made.set(key, `${this.names.id}:${name}`)
    }
    return this.made.get(key)
  }

  file(name, table) {
    const path = `${name}.json`
    this.files = [...this.files.filter(one => one.path !== path), { path, contents: JSON.stringify(table) }]
  }

  /** One of the game's own: `minecraft:chests/shipwreck_supply`. */
  game(path) {
    const java = javas(path)
    return host.javaHas(`loot_table/${java}`) ? `minecraft:${java}` : undefined
  }

  /**
   * An add-on's table that lies where one of the game's own does stands in for it, whatever drops it or is filled from it.
   * (Many packs carry the game's tables along as they are: those change nothing.)
   */
  overGames() {
    const others = []
    this.addon.game.ready([...this.tables.keys()].filter(path => this.game(path)).map(path => `behavior_pack/${path}`))
    const standIn = (path, java) => this.addon.try(path, () => this.standIn(java, this.named(path)))
    for (const [path, table] of this.tables) {
      if (!this.game(path) || alike(table, this.addon.game.behaviour(path))) continue
      standIn(path, javas(path))
      for (const java of alsoOf[javas(path)] ?? []) others.push([path, java])
    }
    for (const [path, java] of others) standIn(path, java)
  }

  /** The table `java` gives what `value` gives. */
  standIn(java, value, of = 'minecraft') {
    const condition = sizes[java]
    this.file(`${of}/loot_table/${java}`, { type: kindOf(java), pools: [{ rolls: 1, entries: [{ type: 'minecraft:loot_table', value }], ...(condition && { condition }) }] })
  }

  pool({ rolls, bonus_rolls: more, entries = [], conditions = [], tiers }, path, killed) {
    const there = tiers ? [] : entries.flatMap(entry => this.entry(entry, path, killed))
    const when = this.when(conditions, killed)
    return there.length && when ? [{ rolls: told(rolls), ...(more !== undefined && { bonus_rolls: told(more, 0, Number) }), entries: there, ...when }] : []
  }

  entry({ type, name, weight = 1, quality = 0, conditions = [], functions = [] }, path, killed) {
    const when = this.when(conditions, killed)
    if (!when) return []
    const about = { weight: Math.max(1, Math.round(weight)), ...(quality && { quality: Math.round(quality) }), ...when }
    if (type === 'empty') return [{ type: 'minecraft:empty', ...about }]
    if (type === 'loot_table') {
      const value = this.named(name, killed)
      if (!value) this.addon.note(`${path}: ${name} in it is no table of the add-on's or the game's`)
      return value ? [{ type: 'minecraft:loot_table', value, ...about }] : []
    }
    // (The wool of a sheep, in its colour.)
    if (killed && functions.some(one => plain(one.function) === 'set_data_from_color_index')) return [{ type: 'minecraft:alternatives', children: wools(), ...about }]
    const item = this.names.item(name, this.data(functions))
    if (!item) this.addon.note(`${path}: there is no ${name}`)
    const modifier = functions.flatMap(one => this.step(one, killed))
    return item ? [{ type: 'minecraft:item', name: item, ...about, ...(modifier.length && { modifier }) }] : []
  }

  /** When it is there: `{}` always, `{ condition }`, `undefined` never. What asks for who killed a mob counts where one was (`killed`). */
  when(conditions, killed) {
    const about = killed ? conditions.map(one => [one, this.asks(one)]) : []
    const terms = about.flatMap(([, term]) => term ?? [])
    const chance = this.chance(conditions.filter(one => !about.some(([other, term]) => other === one && term)))
    if (!(chance > 0)) return undefined
    if (chance < 1) terms.push({ type: 'minecraft:random_chance', chance })
    return terms.length > 1 ? { condition: { type: 'minecraft:all_of', terms } } : terms.length ? { condition: terms[0] } : {}
  }

  /** What a condition asks about the mob and who killed it. */
  asks({ condition, chance = 0, looting_multiplier: more = 0, properties, entity = 'this' }) {
    const kind = plain(condition)
    if (kind === 'killed_by_player' || kind === 'killed_by_player_or_pets') return { type: 'minecraft:killed_by_player' }
    if (kind === 'random_chance_with_looting') {
      const [usual, each] = [Number(chance) || 0, Number(more) || 0]
      const enchanted = { type: 'minecraft:linear', base: usual + each, per_level_above_first: each }
      return { type: 'minecraft:random_chance_with_enchanted_bonus', enchantment: 'minecraft:looting', unenchanted_chance: usual, enchanted_chance: enchanted }
    }
    if (kind === 'entity_properties' && entity === 'this' && typeof properties?.on_fire === 'boolean') {
      return { type: 'minecraft:entity_properties', entity: 'this', predicate: { 'minecraft:flags': { is_on_fire: properties.on_fire } } }
    }
    return undefined
  }

  /** What is done with an item. (What asks for who killed a mob does nothing in a chest.) */
  step({ function: name, count, damage, levels, treasure, name: called, lore, enchants, conditions = [] }, killed) {
    const kind = plain(name)
    const when = this.when(conditions, killed)
    const as = more => (when ? [{ type: `minecraft:${kind}`, ...more, ...when }] : [])
    if (kind === 'set_count') return as({ count: told(count) })
    if (kind === 'set_damage') return as({ damage: told(damage, 1, Number) })
    if (kind === 'enchant_randomly') return as({ options: '#minecraft:on_random_loot' })
    if (kind === 'enchant_with_levels') return as({ levels: told(levels, 30), options: treasure ? '#minecraft:on_random_loot' : '#minecraft:in_enchanting_table' })
    if (kind === 'specific_enchants') return as({ type: 'minecraft:set_enchantments', enchantments: enchantmentsOf(enchants) })
    if (kind === 'set_name' && called) return as({ name: String(called) })
    if (kind === 'set_lore' && Array.isArray(lore)) return as({ lore: lore.map(String), mode: 'append' })
    if (kind === 'furnace_smelt') return as({})
    if (kind === 'looting_enchant' && killed) return as({ type: 'minecraft:enchanted_count_increase', enchantment: 'minecraft:looting', count: told(count, 1, Number) })
    return []
  }

  /** What the table in this file gives: `{ item, min, max, chance }` for each thing. */
  drops(path, depth = 0) {
    const table = this.tables.get(pathOf(path))
    if (!table) throw new Error(`there is no ${path}`)
    const all = []
    for (const { rolls, entries = [], conditions = [], tiers } of table.pools ?? []) {
      if (tiers) continue
      const [least, most] = range(rolls)
      const usual = this.chance(conditions)
      const weights = entries.reduce((sum, { weight = 1 }) => sum + weight, 0)
      for (const entry of entries) {
        const each = (usual * (entry.weight ?? 1) * this.chance(entry.conditions ?? [])) / weights
        if (!(each > 0)) continue
        // (A pool that is rolled several times: how likely it is that one of them gives this.)
        const times = (least + most) / 2
        const chance = Math.min(1, 1 - (1 - Math.min(1, each)) ** times)
        const rolled = entries.length === 1 ? [least, most] : [1, Math.max(1, Math.round(each * times))]
        if (entry.type === 'loot_table') {
          if (depth < 4) all.push(...this.drops(entry.name, depth + 1).map(drop => ({ ...drop, chance: drop.chance * chance })))
        } else if (entry.type === 'item') {
          const [few, many] = this.count(entry.functions ?? [])
          const min = Math.min(255, Math.max(0, Math.round(few * rolled[0])))
          const max = Math.min(255, Math.max(min, Math.round(many * rolled[1])))
          const item = this.names.item(entry.name, this.data(entry.functions ?? []))
          if (!item) this.addon.note(`${path}: there is no ${entry.name}`)
          else if (max > 0) all.push({ item, min, max, chance })
        }
      }
    }
    return all.map(({ chance, ...drop }) => (chance < 1 ? { ...drop, chance } : drop))
  }

  chance(conditions) {
    let all = 1
    for (const { condition = '', chance, default_chance: usual } of conditions) {
      if (/random/.test(condition)) all *= typeof chance === 'string' ? Number(molang(chance)) : (chance ?? usual ?? 1)
    }
    return all
  }

  count(functions) {
    const set = functions.find(one => /set_count$/.test(one.function))
    return range(set?.count)
  }

  data(functions) {
    const set = functions.find(one => /set_data$/.test(one.function))
    return typeof set?.data === 'number' ? set.data : 0
  }
}
