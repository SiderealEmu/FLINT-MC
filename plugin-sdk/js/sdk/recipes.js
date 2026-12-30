// Recipes as the game's own files write them, and recipes without a name.
import { ticks } from './convert.js'

const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value)

// Where something cooks, and how many times as long it takes in a furnace: `cook-ticks` is said for that.
const cooking = { smelting: ['furnace', 1], blasting: ['blast-furnace', 2], smoking: ['smoker', 2], campfire_cooking: ['campfire', 1 / 3] }
/** `{ item: 'stick' }`, `{ tag: 'planks' }`: an ingredient as older files have it. */
const ingredient = one => (isObject(one) ? one.item ?? (one.tag ? `#${one.tag}` : one) : one)

/** `'awkward_potion'` is a bottle with that in it. */
const bottled = what => {
  const [, of] = /^(?:minecraft:)?(?:(awkward|thick|mundane|water)|(?!splash_|lingering_)(\w+)_potion)$/.exec(what)?.filter((one, i) => !i || one) ?? []
  return of ? { bottle: 'potion', potion: of } : { bottle: what }
}

const ways = {
  shaped: ({ pattern, shape = pattern, key, ingredients = key, keys = ingredients, ...more }) => [{ shaped: { pattern: shape, key: isObject(keys) ? Object.fromEntries(Object.entries(keys).map(([sign, one]) => [sign, ingredient(one)])) : keys } }, more],
  shapeless: ({ ingredients, ...more }) => [{ shapeless: Array.isArray(ingredients) ? ingredients.map(ingredient) : ingredients }, more],
  stonecutting: ({ input, ingredient: from = input, ...more }) => [{ stonecutting: ingredient(from) }, more],
  smithing: ({ ingredient: all, template = all?.[0], base = all?.[1], addition = all?.[2], ...more }) => [{ smithing: { template: ingredient(template), base: ingredient(base), addition: ingredient(addition) } }, more],
  // (`{ brewing: 'awkward_potion', reagent: 'ruby', output: 'tonic' }`)
  brewing: ({ input, bottle = input, potion, makesPotion, ingredient: with_, reagent = with_, ...more }) => [{ brewing: { ...bottled(bottle), ...(potion && { potion }), reagent: ingredient(reagent), makesPotion } }, more],
}
for (const [kind, [station, times]] of Object.entries(cooking)) {
  ways[kind] = ({ input, ingredient: from = input, time, cookingtime = time, xp, experience = xp, ...more }) => {
    const cookTicks = cookingtime === undefined ? undefined : Math.round(ticks(cookingtime, 'content.recipes: cookingtime') * times)
    return [{ cooking: { ingredient: ingredient(from), stations: [station], cookTicks, experience } }, more]
  }
}

/** `{ type: 'shaped', pattern: ['##'], key: { '#': 'ruby' }, result: { id: 'ruby_block', count: 2 } }`; `type` can be left out. */
export function asRecipe(recipe) {
  if (!isObject(recipe)) return recipe
  const { type, category, group, output, result = output, show_notification, ...rest } = recipe
  // (`{ shaped: ['##'], key: { ... } }`, `{ smelting: 'ruby_ore' }`)
  const short = type === undefined && Object.keys(ways).find(kind => (kind === 'shaped' || kind === 'smithing' ? Array.isArray(rest[kind]) : (Object.hasOwn(cooking, kind) || (kind === 'brewing' && typeof rest.brewing === 'string')) && Object.hasOwn(rest, kind)))
  const { [short || '']: own, ...others } = rest
  const said = short ? { ...others, ...(short === 'shaped' ? { pattern: own } : short === 'brewing' ? { bottle: own } : isObject(own) && !own.item && !own.tag ? own : { ingredient: own }) } : rest
  const kind = short || (type === undefined ? (Array.isArray(rest.pattern ?? rest.shape) ? 'shaped' : Array.isArray(rest.ingredients) ? 'shapeless' : undefined) : String(type).replace(/^minecraft:/, '').replace(/^crafting_(?=shap)|_transform$/, ''))
  const makes = result === undefined ? {} : isObject(result) && Object.keys(result).every(key => ['id', 'item', 'count'].includes(key)) ? { output: result.id ?? result.item, ...(result.count !== undefined && { count: result.count }) } : { output: result }
  if (kind === undefined) return { ...rest, ...makes }
  if (!Object.hasOwn(ways, kind)) throw new TypeError(`content.recipes: "${type}" is none of ${Object.keys(ways).join(', ')}, which a recipe's type can be`)
  const [input, more] = ways[kind](said)
  return { ...more, ...makes, ...input }
}

/** Recipes that are given no name are called by what they make: `ruby`, `ruby_2`. */
export function recipesOf(recipes) {
  const all = recipes.map(asRecipe)
  const names = new Set(all.map(one => one?.name))
  return all.map(one => {
    if (typeof one?.output !== 'string' || one.name !== undefined) return one
    const word = one.output.split(':').at(-1)
    let name = word
    for (let n = 2; names.has(name); n++) name = `${word}_${n}`
    names.add(name)
    return { ...one, name }
  })
}
