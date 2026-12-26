// The recipes of an add-on.

const list = value => (value === undefined ? [] : Array.isArray(value) ? value : [value])
const stations = { furnace: 'furnace', blast_furnace: 'blast-furnace', smoker: 'smoker', campfire: 'campfire', soul_campfire: 'campfire' }

/** Java's name of a potion of Bedrock's. */
export const potionOf = name => name.replace('nightvision', 'night_vision').replace(/^long_mundane$/, 'mundane')

/** All of a recipe file, as `content.recipes` takes them. */
export function recipesOf(names, file, name) {
  const [kind, recipe] = Object.entries(file).find(([key]) => key.startsWith('minecraft:recipe_')) ?? []
  if (!recipe) throw new Error('it is no recipe')
  const tags = recipe.tags ?? ['crafting_table']
  const result = list(recipe.result)[0]
  const makes = of => ({ output: names.sure(typeof of === 'string' ? of : of?.item, of?.data), count: Math.min(64, Math.max(1, of?.count ?? 1)) })
  const one = (input, of = result) => [{ name, input, ...makes(of) }]

  if (kind === 'minecraft:recipe_shaped') {
    const rows = recipe.pattern
    const used = new Set(rows.join('').replaceAll(' ', ''))
    const key = Object.entries(recipe.key).filter(([sign]) => used.has(sign)).map(([sign, item]) => [sign, names.ingredient(item)])
    const width = Math.max(...rows.map(row => row.length))
    return one({ shaped: { pattern: rows.map(row => row.padEnd(width)), key } })
  }
  if (kind === 'minecraft:recipe_shapeless') {
    const ingredients = recipe.ingredients.flatMap(item => Array(item.count ?? 1).fill(names.ingredient(item)))
    if (tags.includes('stonecutter')) return one({ stonecutting: ingredients[0] })
    return one({ shapeless: ingredients })
  }
  if (kind === 'minecraft:recipe_furnace') {
    const where = [...new Set(tags.flatMap(tag => stations[tag] ?? []))]
    if (!where.length) throw new Error('nothing cooks it')
    return one({ cooking: { ingredient: names.ingredient(recipe.input), stations: where, cookTicks: 200, experience: 0 } }, recipe.output)
  }
  if (kind === 'minecraft:recipe_smithing_transform') {
    const { template, base, addition } = recipe
    return one({ smithing: { template: template && names.ingredient(template), base: names.ingredient(base), addition: names.ingredient(addition) } })
  }
  if (kind === 'minecraft:recipe_brewing_mix' || kind === 'minecraft:recipe_brewing_container') {
    const { input, reagent, output } = recipe
    // (`minecraft:potion_type:awkward`, or an item.)
    const bottle = of => {
      const [, how = '', potion] = /^(?:minecraft:)?(splash_|lingering_)?potion_type:(\w+)$/i.exec(of) ?? []
      return potion ? [`minecraft:${how.toLowerCase()}potion`, `minecraft:${potionOf(potion.toLowerCase())}`] : [names.sure(of)]
    }
    const [from, potion] = bottle(typeof input === 'string' ? input : input.item)
    const [into, makesPotion] = bottle(typeof output === 'string' ? output : output.item)
    return [{ name, input: { brewing: { bottle: from, potion, reagent: names.sure(reagent?.item ?? reagent), makesPotion } }, output: into, count: 1 }]
  }
  throw new Error(`${kind} is not known here`)
}
