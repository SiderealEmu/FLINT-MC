// Ores that an add-on puts into new land: a feature of Bedrock's (`features`) and the rule that says where (`feature_rules`).
import { molang } from './molang.js'
import { biomesOf } from './mobs.js'

const list = value => (value === undefined ? [] : Array.isArray(value) ? value : [value])
const number = value => Number(molang(value ?? 0)) || 0

export function oresOf(addon, names) {
  const ores = new Map(addon.all(addon.behaviours, 'features').flatMap(([, file]) => {
    const ore = file['minecraft:ore_feature']
    return ore ? [[ore.description.identifier, ore]] : []
  }))
  const all = []
  for (const [path, file] of addon.all(addon.behaviours, 'feature_rules')) {
    const { description, conditions = {}, distribution = {} } = file['minecraft:feature_rules'] ?? {}
    const ore = ores.get(description?.places_feature)
    if (!ore) {
      if (description) addon.note(`${path} is left out: Flint puts ores of add-ons into the land, and nothing else`)
      continue
    }
    addon.try(path, () => {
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
      const biomes = biomesOf(conditions['minecraft:biome_filter'])
      all.push({
        name: names.nameOf(description.identifier),
        dimension: biomes.includes('#minecraft:is_nether') ? 'minecraft:the_nether' : biomes.includes('#minecraft:is_end') ? 'minecraft:the_end' : 'minecraft:overworld',
        biomes,
        part: {
          ore: {
            targets: targets.slice(0, 16),
            size: Math.min(64, Math.max(1, Math.round(ore.count ?? 9))),
            veins: Math.min(256, Math.max(0.01, number(distribution.iterations ?? 1) * chance)),
            lowest: Math.min(lowest, highest),
            highest: Math.max(lowest, highest),
            spread: how === 'triangle' || how === 'gaussian' ? 'middle' : 'even',
          },
        },
      })
    })
  }
  return all
}
