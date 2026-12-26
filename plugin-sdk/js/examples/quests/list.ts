/** What players do for a quest. */
export type Deed = 'harvest' | 'slay' | 'fish' | 'breed' | 'trade'

export interface Quest {
  title: string
  /** What there is to do, in a sentence. */
  how: string
  deed: Deed
  /** With which block, mob or item; anything will do if this is left out. */
  what?: string
  times: number
  reward: [item: `minecraft:${string}`, count: number]
}

export const quests: Quest[] = [
  { title: 'Bread for all', how: 'harvest 32 ripe wheat', deed: 'harvest', what: 'minecraft:wheat[age=7]', times: 32, reward: ['minecraft:golden_carrot', 8] },
  { title: 'Rabbit food', how: 'harvest 32 ripe carrots', deed: 'harvest', what: 'minecraft:carrots[age=7]', times: 32, reward: ['minecraft:emerald', 4] },
  { title: 'Quiet nights', how: 'slay 10 zombies', deed: 'slay', what: 'minecraft:zombie', times: 10, reward: ['minecraft:iron_ingot', 12] },
  { title: 'Bone collector', how: 'slay 10 skeletons', deed: 'slay', what: 'minecraft:skeleton', times: 10, reward: ['minecraft:spectral_arrow', 16] },
  { title: 'No more holes', how: 'slay 5 creepers', deed: 'slay', what: 'minecraft:creeper', times: 5, reward: ['minecraft:diamond', 2] },
  { title: 'Gone fishing', how: 'catch 8 things in the water', deed: 'fish', times: 8, reward: ['minecraft:experience_bottle', 8] },
  { title: 'New in the pen', how: 'breed 3 pairs of cows', deed: 'breed', what: 'minecraft:cow', times: 3, reward: ['minecraft:cooked_beef', 16] },
  { title: 'Good business', how: 'trade 5 times with villagers', deed: 'trade', times: 5, reward: ['minecraft:emerald', 6] },
]
