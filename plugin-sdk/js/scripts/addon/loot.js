// Bedrock's loot tables: as the lists of drops that blocks and mobs of plugins have, and as files of a data pack, for chests and scripts.
import { molang } from './molang.js'

const range = (value, otherwise = 1) => {
  if (value === undefined) return [otherwise, otherwise]
  if (typeof value === 'number') return [value, value]
  const { min = otherwise, max = min } = Array.isArray(value) ? { min: value[0], max: value[1] } : value
  return [min, max]
}

const pathOf = path => path.replace(/^\.?\//, '').toLowerCase()
/** A number of a data pack. */
const told = (value, otherwise, of = Math.round) => {
  const [min, max] = range(value, otherwise).map(one => of(Number(one) || 0))
  return max > min ? { type: 'minecraft:uniform', min, max } : min
}

export class Loot {
  /** What Flint calls those that are files of a data pack now, by their paths, and the files. */
  made = new Map()
  files = []

  constructor(addon, names) {
    this.addon = addon
    this.names = names
    this.tables = new Map(addon.all(addon.behaviours, 'loot_tables').map(([path, table]) => [path.toLowerCase(), table]))
  }

  /** What Flint calls the table in this file: `cool:addon/chests/hut`. Undefined: the add-on has none there. */
  named(path) {
    const key = pathOf(path)
    if (!this.made.has(key) && this.tables.has(key)) {
      // (Until it is done, whoever names it goes round in a circle.)
      this.made.set(key, undefined)
      const name = `addon/${key.replace(/^loot_tables\//, '').replace(/\.json$/, '').replace(/[^a-z0-9_./-]/g, '_')}`
      const pools = (this.tables.get(key).pools ?? []).flatMap(pool => this.pool(pool, path))
      this.files.push({ path: `${this.names.id}/loot_table/${name}.json`, contents: JSON.stringify({ type: 'minecraft:chest', pools }) })
      this.made.set(key, `${this.names.id}:${name}`)
    }
    return this.made.get(key)
  }

  pool({ rolls, bonus_rolls: more, entries = [], conditions = [], tiers }, path) {
    const there = tiers ? [] : entries.flatMap(entry => this.entry(entry, path))
    const when = this.when(conditions)
    return there.length && when ? [{ rolls: told(rolls), ...(more !== undefined && { bonus_rolls: told(more, 0, Number) }), entries: there, ...when }] : []
  }

  entry({ type, name, weight = 1, quality = 0, conditions = [], functions = [] }, path) {
    const when = this.when(conditions)
    if (!when) return []
    const about = { weight: Math.max(1, Math.round(weight)), ...(quality && { quality: Math.round(quality) }), ...when }
    if (type === 'empty') return [{ type: 'minecraft:empty', ...about }]
    if (type === 'loot_table') {
      const value = this.named(name)
      if (!value) this.addon.note(`${path}: ${name} in it is no table of the add-on's`)
      return value ? [{ type: 'minecraft:loot_table', value, ...about }] : []
    }
    const item = this.names.item(name, this.data(functions))
    if (!item) this.addon.note(`${path}: there is no ${name}`)
    const modifier = functions.flatMap(one => this.step(one))
    return item ? [{ type: 'minecraft:item', name: item, ...about, ...(modifier.length && { modifier }) }] : []
  }

  /** How likely it is, `undefined` if that is never. */
  when(conditions) {
    const chance = this.chance(conditions)
    return chance >= 1 ? {} : chance > 0 ? { condition: { type: 'minecraft:random_chance', chance } } : undefined
  }

  /** What is done with an item. (What asks for who killed a mob does nothing in a chest.) */
  step({ function: name = '', count, damage, levels, treasure, name: called, lore }) {
    const kind = name.replace(/^minecraft:/, '')
    const as = more => [{ type: `minecraft:${kind}`, ...more }]
    if (kind === 'set_count') return as({ count: told(count) })
    if (kind === 'set_damage') return as({ damage: told(damage, 1, Number) })
    if (kind === 'enchant_randomly') return as({ options: '#minecraft:on_random_loot' })
    if (kind === 'enchant_with_levels') return as({ levels: told(levels, 30), options: treasure ? '#minecraft:on_random_loot' : '#minecraft:in_enchanting_table' })
    if (kind === 'set_name' && called) return as({ name: String(called) })
    if (kind === 'set_lore' && Array.isArray(lore)) return as({ lore: lore.map(String), mode: 'append' })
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
