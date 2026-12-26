// Which families a mob belongs to, as Bedrock has it: `world.getDimension('overworld').getEntities({ families: ['monster'] })`.
const words = text => text.split(' ')
const monsters = new Set(words('blaze wither endermite zombie guardian evocation_illager silverfish magma_cube ghast drowned vex ravager stray slime witch vindicator shulker pillager elder_guardian spider enderman zombie_pigman skeleton husk creeper wither_skeleton phantom cave_spider piglin piglin_brute hoglin zoglin warden breeze bogged creaking zombie_villager zombie_villager_v2 parched camel_husk zombie_nautilus'))
const undead = new Set(words('wither zombie drowned stray skeleton_horse zombie_pigman skeleton husk wither_skeleton phantom zombie_horse zoglin bogged zombie_villager zombie_villager_v2 parched camel_husk zombie_nautilus'))
const more = {
  wither: 'skeleton', endermite: 'arthropod', silverfish: 'arthropod', spider: 'arthropod', cave_spider: 'arthropod', bee: 'arthropod', evocation_illager: 'illager', vindicator: 'illager', pillager: 'illager', ravager: 'illager',
  drowned: 'zombie', husk: 'zombie', zombie_villager: 'zombie', zombie_villager_v2: 'zombie', stray: 'skeleton', bogged: 'skeleton', parched: 'skeleton', wither_skeleton: 'skeleton',
}
const called = {
  magma_cube: 'magmacube', villager_v2: 'villager', zombie_villager_v2: 'zombie_villager', snow_golem: 'snowgolem', iron_golem: 'irongolem', skeleton_horse: 'skeletonhorse', zombie_horse: 'zombiehorse', polar_bear: 'polarbear', elder_guardian: 'guardian_elder',
  wither_skeleton: 'wither', mooshroom: 'mushroomcow', ender_dragon: 'dragon', cave_spider: 'cavespider', lightning_bolt: 'lightning', chest_boat: 'boat',
}
const lifeless = /^(boat|chest_boat|tnt|armor_stand|(\w+_)?minecart)$/
const fish = /^(cod|salmon|tropicalfish|pufferfish)$/

/** The families of one of the game's own mobs, by Bedrock's name without `minecraft:`. */
export function familiesOf(name) {
  if (name === 'player') return ['player']
  if (fish.test(name)) return [name, 'fish']
  const all = [called[name] ?? (/minecart$/.test(name) ? 'minecart' : name)]
  if (more[name]) all.push(more[name])
  if (undead.has(name)) all.push('undead')
  if (monsters.has(name)) all.push('monster')
  all.push(lifeless.test(name) ? 'inanimate' : 'mob')
  return all
}
