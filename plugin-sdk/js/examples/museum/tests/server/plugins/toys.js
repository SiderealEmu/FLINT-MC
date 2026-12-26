// A plugin for the museum to show: two blocks, one of them a flower, three items and a mob.
import toy from './toys/toy.png'

export default plugin({
  name: 'Toys',
  content: {
    blocks: [
      { name: 'cube', displayName: 'Toy cube', texture: toy },
      { name: 'daisy', displayName: 'Toy daisy', texture: toy, plant: {} },
    ],
    items: ['car', 'top', 'kite'].map(name => ({ name, displayName: `Toy ${name}`, texture: toy })),
    mobs: [{ name: 'dog', displayName: 'Toy dog', madeLike: 'minecraft:wolf' }],
  },
})
