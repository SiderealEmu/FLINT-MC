// A script: a lamp whose light a hand turns up and down, and a lava lamp. Put this file into the server's plugins folder,
// and that is all: the pictures are the game's own, so there is nothing to draw and nothing to bring along.
const [dark, lit] = ['minecraft:block/redstone_lamp', 'minecraft:block/redstone_lamp_on']
const LIGHT = [0, 5, 10, 15]
// (Twenty pictures of lava lie one below the other: down the column and up again, or it would jump.)
const DOWN = [...Array(20).keys()]

export default plugin({
  description: 'Lamps with a dimmer, and one with lava in it',
  content: {
    blocks: [
      {
        name: 'lamp',
        displayName: 'Dimmable Lamp',
        texture: dark,
        hardness: 0.3,
        properties: [{ name: 'level', values: LIGHT.map((light, level) => ({ name: `${level}`, light, texture: light ? lit : dark })) }],
      },
      {
        name: 'lava_lamp',
        displayName: 'Lava Lamp',
        texture: 'minecraft:block/lava_still',
        top: 'minecraft:block/cut_copper',
        bottom: 'minecraft:block/cut_copper',
        light: 12,
        hardness: 0.3,
        moves: { ticks: 5, blend: true, order: [...DOWN, ...DOWN.slice().reverse()] },
      },
    ],
    recipes: [
      { name: 'lamp', input: { shapeless: ['minecraft:redstone_lamp', 'minecraft:comparator'] }, output: 'lamps:lamp' },
      { name: 'lava_lamp', input: { shapeless: ['minecraft:redstone_lamp', 'minecraft:magma_block'] }, output: 'lamps:lava_lamp' },
    ],
  },
  // A click makes it brighter, and one while sneaking darker.
  onInteract(player, hand, item, block) {
    const level = Number(block && /^lamps:lamp\[level=(\d)/.exec(server.getBlock(block))?.[1])
    if (hand !== 'main-hand' || Number.isNaN(level) || (player.sneaking && item)) return
    const next = (level + (player.sneaking ? LIGHT.length - 1 : 1)) % LIGHT.length
    server.setBlock(block, `lamps:lamp[level=${next}]`)
    server.playSound('minecraft:block.lever.click', block, 0.3, 0.5 + next / 6)
    return false
  },
})
