// What merchants sell: Bedrock's trade tables as the files a data pack has for that (`trade_set`, `villager_trade`). Those of
// the game's own villagers stand in for the game's, and a mob of the add-on's has sets in its own name.
import * as host from 'flint:script/source'
import { alike } from './json.js'
import { pathOf, plain, told } from './loot.js'
import { potionOf } from './recipes.js'

/** What Java calls the professions, by the files of their trades. */
const jobs = {
  armorer: 'armorer', butcher: 'butcher', cartographer: 'cartographer', cleric: 'cleric', farmer: 'farmer', fisherman: 'fisherman', fletcher: 'fletcher',
  leather_worker: 'leatherworker', librarian: 'librarian', shepherd: 'shepherd', stone_mason: 'mason', tool_smith: 'toolsmith', weapon_smith: 'weaponsmith',
  wandering_trader: 'wandering_trader',
}
const jobOf = path => jobs[/^trading\/economy_trades\/(\w+)_trades\.json$/.exec(path)?.[1]]

/** Where a map of Bedrock's leads, as Java has it: its item, its mark and the tag of the places. */
const maps = {
  monument: ['ocean_monument_map', 'monument', 'on_ocean_monument_maps'],
  mansion: ['woodland_mansion_map', 'mansion', 'on_woodland_mansion_maps'],
  trial_chambers: ['buried_trial_chambers_map', 'trial_chambers', 'on_buried_trial_chambers_maps'],
  swamp_hut: ['swamp_hut_map', 'swamp_hut', 'on_swamp_hut_maps'],
  jungle_temple: ['jungle_pyramid_map', 'jungle_temple', 'on_jungle_pyramid_maps'],
  ...Object.fromEntries(['desert', 'plains', 'savanna', 'snowy', 'taiga'].map(kind => [`village_${kind}`, [`${kind}_village_map`, `village_${kind}`, `on_${kind}_village_maps`]])),
}
const mapOf = where => maps[{ oceanmonument: 'monument', woodlandmansion: 'mansion', ocean_monument: 'monument', woodland_mansion: 'mansion', village_snow: 'village_snowy' }[where] ?? where]

/** Where villagers are from, by Bedrock's number for it. */
const from = ['plains', 'desert', 'jungle', 'savanna', 'snow', 'swamp', 'taiga']

/** The experience at which a villager reaches each level, which every client knows. */
const levels = [0, 10, 70, 150, 250]
const unlimited = 2147483647
const waysMost = 256

/**
 * The tiers of a table as Java's levels: `[{ groups, times }]`, at most five. The game's clients know one ladder of experience only,
 * so what a trade counts for is `times` as much as the table says, and the next level comes after as many trades as there.
 */
export function levelsOf({ tiers = [] }) {
  const all = []
  for (const [at, tier] of tiers.entries()) {
    const asks = tier.total_exp_required ?? at
    const groups = tier.groups ?? [{ trades: tier.trades }]
    if (all.length && (asks <= all.at(-1).asks || all.length === levels.length)) all.at(-1).groups.push(...groups)
    else all.push({ asks: Math.max(0, asks), groups: [...groups] })
    // (Nothing comes after one like this.)
    if (asks < 0) break
  }
  return all.map(({ asks, groups }, at) => ({ groups, times: at + 1 < all.length ? (levels[at + 1] - levels[at]) / (all[at + 1].asks - asks) : 1 }))
}

export class Trades {
  files = new Map()
  /** The sets of the tables that mobs of the add-on's sell from. */
  made = new Map()

  constructor(addon, names, loot) {
    Object.assign(this, { addon, names, loot })
    this.tables = new Map(addon.all(addon.behaviours, 'trading').map(([path, table]) => [path.toLowerCase(), table]))
  }

  file(path, contents) {
    this.files.set(path, { path: `${path}.json`, contents: JSON.stringify(contents) })
  }

  /** A table that lies where one of the game's does stands in for it: those levels of it that are not as the game has them. */
  overGames() {
    const theirs = [...this.tables].filter(([path]) => jobOf(path))
    this.addon.game.ready(theirs.map(([path]) => `behavior_pack/${path}`))
    for (const [path, table] of theirs) this.addon.try(path, () => this.standIn(jobOf(path), path, levelsOf(table), levelsOf(this.addon.game.behaviour(path) ?? {})))
  }

  standIn(job, path, now, before) {
    if (alike(now, before)) return
    if (job === 'wandering_trader') {
      // (Java's has three sets, which are drawn from one after the other.)
      const all = now.flatMap(({ groups }) => groups)
      for (const [part, groups] of [['buying', all], ['uncommon', []], ['common', []]]) this.file(`minecraft/trade_set/${job}/${part}`, this.set(groups, path, part, 1, true))
      return
    }
    for (const at of levels.keys()) {
      if (alike(now[at], before[at])) continue
      this.file(`minecraft/trade_set/${job}/level_${at + 1}`, this.set(now[at]?.groups ?? [], path, at + 1, now[at]?.times, true))
    }
  }

  /** The mob `name` sells what the table in this file says; `restocks`: new goods come when they have sold out. */
  own(id, name, path, restocks) {
    const key = pathOf(path)
    if (!this.made.has(key)) this.made.set(key, this.addon.try(path, () => this.setsOf(key)) ?? [])
    const sets = this.made.get(key)
    if (!sets.length) return void this.addon.note(`${id} has nothing to sell: there is no ${path}`)
    for (const [at, set] of sets.entries()) this.file(`${this.names.id}/trade_set/${name}/level_${at + 1}`, { ...set, ...(!restocks && { 'flint:restocks': false }) })
  }

  setsOf(path) {
    const table = this.tables.get(path)
    if (table) return levelsOf(table).map(({ groups, times }, at) => this.set(groups, path, at + 1, times))
    // One that sells what the game's own do.
    const job = jobOf(path)
    const theirs = (amount, part) => ({ amount, trades: `#minecraft:${job}/${part}` })
    if (job === 'wandering_trader') return [grouped([theirs(2, 'buying'), theirs(2, 'uncommon'), theirs(5, 'common')])]
    return job ? levels.map((_, at) => theirs(2, `level_${at + 1}`)) : []
  }

  /** The set of one level: from each group so many as it says, or all. `villagers`: whether they are the game's own. */
  set(groups, path, part, times = 1, villagers = false) {
    const folder = `addon/${path.replace(/^trading\/|\.json$/g, '').replace(/[^a-z0-9_./-]/g, '_')}/${part}`
    return grouped(groups.map(({ trades = [], num_to_select: some }, group) => {
      const ids = trades.flatMap((trade, at) => {
        const made = this.addon.try(`a trade in ${path}`, () => this.trade(trade, times, path, villagers))
        if (!made) return []
        const name = `${folder}/${group + 1}_${at + 1}`
        this.file(`${this.names.id}/villager_trade/${name}`, made)
        return [`${this.names.id}:${name}`]
      })
      return { amount: Math.min(some > 0 ? some : ids.length, ids.length), trades: ids }
    }))
  }

  /** One trade. Where Bedrock has a choice of goods or prices, each merchant gets one of them. */
  trade({ wants = [], gives = [], max_uses: uses = 7, reward_exp: rewards = true, trader_exp: experience = 1 }, times, path, villagers) {
    if (uses === 0) return undefined
    const about = {
      max_uses: uses < 0 ? unlimited : Math.max(1, Math.round(uses)),
      xp: experience > 0 ? Math.max(1, Math.round(experience * times)) : 0,
      ...(rewards === false && { 'flint:reward_experience': false }),
    }
    const all = []
    for (const first of choices(wants[0])) {
      for (const second of wants[1] ? choices(wants[1]) : [undefined]) {
        for (const given of choices(gives[0]).flatMap(kinds)) {
          const way = all.length < waysMost && this.way(first, second, given, path, villagers)
          if (way) all.push({ ...way, ...about })
        }
      }
    }
    return all.length > 1 ? { ...all[0], 'flint:one_of': all } : all[0]
  }

  way(first, second, given, path, villagers) {
    const only = villagers && given.filters ? from.filter((_, at) => this.meets(given.filters, at, path)) : from
    const wants = [first, second].map(one => one && this.stack(one, path))
    const { free, modifier, ...gives } = this.given(given, path) ?? {}
    if (!only.length || !gives.id || !wants[0] || (second && !wants[1])) return undefined
    const asks = { 'minecraft:predicates': { 'minecraft:villager/variant': only.map(kind => `minecraft:${kind}`) } }
    return {
      wants: { ...wants[0], ...(free !== undefined && { count: free }) },
      ...(second && { additional_wants: wants[1] }),
      gives,
      ...(modifier.length && { given_item_modifier: modifier }),
      ...(free !== undefined && { double_trade_price_enchantments: '#minecraft:double_trade_price' }),
      ...(first.price_multiplier > 0 && { reputation_discount: first.price_multiplier }),
      ...(only.length < from.length && { merchant_predicate: { type: 'minecraft:entity_properties', entity: 'this', predicate: asks } }),
    }
  }

  /** Whether goods are for villagers from there. */
  meets(filter, at, path) {
    const all = one => (Array.isArray(one) ? one : [one])
    if (Array.isArray(filter)) return filter.every(one => this.meets(one, at, path))
    if (filter.all_of) return all(filter.all_of).every(one => this.meets(one, at, path))
    if (filter.any_of) return all(filter.any_of).some(one => this.meets(one, at, path))
    if (filter.none_of) return !all(filter.none_of).some(one => this.meets(one, at, path))
    if (filter.test === 'is_mark_variant') return (filter.value === at) !== ['!=', '<>', 'not'].includes(filter.operator)
    if (filter.test !== 'in_overworld') this.addon.note(`${path}: who sells something does not depend on ${filter.test} here`)
    return true
  }

  /** An item and how many, as a price: `{ id, count, components }`. */
  stack({ item, quantity = 1 }, path, data = 0) {
    const id = item && this.names.item(item, data)
    if (!id) return void this.addon.note(`${path}: there is no ${item}`)
    const number = Number(/:(\d+)$/.exec(item)?.[1] ?? data)
    // (A bottle has its potion in this number, an arrow one more.)
    const tipped = id === 'minecraft:tipped_arrow'
    const potion = tipped || /^minecraft:(\w+_)?potion$/.test(id) ? host.javaPotion(number - (tipped ? 1 : 0)) : undefined
    return { id, count: told(quantity), ...(potion && (tipped || /:\d+$/.test(item)) && { components: { 'minecraft:potion_contents': { potion: `minecraft:${potion}` } } }) }
  }

  /** The goods: what `villager_trade` has under `gives`, with a `modifier`; `free`: what a book costs besides its enchantment. */
  given({ functions = [], ...item }, path) {
    const made = this.stack(item, path, item.data)
    if (!made) return undefined
    const { count, ...gives } = made
    const modifier = []
    let free
    // (How many it is has to be a number here, and is drawn afterwards if it is not.)
    if (typeof count === 'number') gives.count = Math.min(99, Math.max(1, count))
    else modifier.push({ type: 'minecraft:set_count', count })
    for (const one of functions) {
      const kind = plain(one.function)
      if (kind === 'enchant_with_levels') {
        modifier.push({ type: 'minecraft:enchant_with_levels', levels: told(one.levels, 30), options: one.treasure ? '#minecraft:on_random_loot' : '#minecraft:on_traded_equipment', include_additional_cost_component: true })
      } else if (kind === 'enchant_book_for_trading') {
        gives.id = 'minecraft:enchanted_book'
        free = Math.max(0, Math.round(one.base_cost ?? 2) - 2)
        modifier.push({ type: 'minecraft:enchant_randomly', options: '#minecraft:tradeable', only_compatible: false, include_additional_cost_component: true })
      } else if (kind === 'random_dye') {
        modifier.push({ type: 'minecraft:set_random_dyes', number_of_dyes: { type: 'minecraft:add', inputs: [1, { type: 'minecraft:binomial', n: 2, p: 0.75 }] } })
      } else if (kind === 'set_potion') {
        if (gives.id === 'minecraft:arrow') gives.id = 'minecraft:tipped_arrow'
        gives.components = { 'minecraft:potion_contents': { potion: `minecraft:${potionOf(plain(one.id))}` } }
      } else if (kind === 'exploration_map') {
        const [id, decoration, places] = mapOf(plain(one.destination)) ?? []
        if (!id) return void this.addon.note(`${path}: there are no maps that lead to ${one.destination}`)
        gives.id = `minecraft:${id}`
        // (Where there is none, there is nothing to sell.)
        const found = { type: 'minecraft:filtered', item_filter: { predicates: { 'minecraft:map_id': {} } }, on_fail: { type: 'minecraft:discard' } }
        modifier.push({ type: 'minecraft:exploration_map', decoration: `minecraft:${decoration}`, destination: `#minecraft:${places}`, search_radius: 100 }, found)
      } else if (kind !== 'set_count') modifier.push(...this.loot.step(one, false))
    }
    return { ...gives, modifier, free }
  }
}

/** One of several, if there are several. */
const choices = one => (one ? (one.choice ?? [one]) : [])

/** Goods of which each merchant has another kind: beds in any colour. */
function kinds(given) {
  const drawn = given.functions?.find(one => plain(one.function) === 'random_aux_value')
  if (!drawn) return [given]
  const { min = 0, max = min } = typeof drawn.values === 'object' ? drawn.values : { min: drawn.values }
  return Array.from({ length: Math.min(waysMost, Math.max(0, max - min) + 1) }, (_, at) => ({ ...given, data: min + at, functions: given.functions.filter(one => one !== drawn) }))
}

/** Several groups in one set. The usual parts of a set are for who does not know them. */
function grouped(groups) {
  if (groups.length === 1) return groups[0]
  const trades = groups.map(one => one.trades)
  const listed = trades.every(Array.isArray) ? trades.flat() : []
  return { amount: Math.min(listed.length, groups.reduce((sum, { amount }) => sum + amount, 0)), trades: listed, ...(groups.length && { 'flint:groups': groups }) }
}
