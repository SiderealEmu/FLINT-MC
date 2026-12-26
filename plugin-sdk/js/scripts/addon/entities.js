// What Bedrock calls some of the game's mobs and other entities, by Java's names, and the other way.
export const bedrocks = {
  zombified_piglin: 'zombie_pigman', evoker: 'evocation_illager', zombie_villager: 'zombie_villager_v2', villager: 'villager_v2', experience_orb: 'xp_orb', experience_bottle: 'xp_bottle',
  end_crystal: 'ender_crystal', fishing_bobber: 'fishing_hook', firework_rocket: 'fireworks_rocket', tropical_fish: 'tropicalfish', eye_of_ender: 'eye_of_ender_signal', trident: 'thrown_trident',
  evoker_fangs: 'evocation_fang', spectral_arrow: 'arrow', splash_potion: 'splash_potion', furnace_minecart: 'furnace_minecart', spawner_minecart: 'spawner_minecart',
}
export const javaMobs = { ...Object.fromEntries(Object.entries(bedrocks).map(([java, theirs]) => [theirs, java])), arrow: 'arrow', villager: 'villager', zombie_villager: 'zombie_villager', boat: 'oak_boat', chest_boat: 'oak_chest_boat' }
