// Bedrock's loot tables as the lists of drops that blocks and mobs of plugins have.
import { molang } from './molang.js'

const range = (value, otherwise = 1) => {
  if (value === undefined) return [otherwise, otherwise]
  if (typeof value === 'number') return [value, value]
  const { min = otherwise, max = min } = Array.isArray(value) ? { min: value[0], max: value[1] } : value
  return [min, max]
}

export class Loot {
  constructor(addon, names) {
    this.addon = addon
    this.names = names
    this.tables = new Map(addon.all(addon.behaviours, 'loot_tables').map(([path, table]) => [path.toLowerCase(), table]))
  }

  /** What the table in this file gives: `{ item, min, max, chance }` for each thing. */
  drops(path, depth = 0) {
    const table = this.tables.get(path.replace(/^\.?\//, '').toLowerCase())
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
