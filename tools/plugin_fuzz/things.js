// Random things of a plugin's own: items, blocks, models, mobs, sounds and so on. Most of what is
// random in them lies within what is allowed; the server says in its log what it left out, and why.
import { moving } from './moving.js'
import words from './words.json'

const letters = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'
const bytes = text => {
  const out = []
  let [held, bits] = [0, 0]
  for (const c of text) {
    if (c === '=') break
    held = ((held << 6) | letters.indexOf(c)) & 0xffffff
    bits += 6
    if (bits >= 8) out.push((held >> (bits -= 8)) & 255)
  }
  return new Uint8Array(out)
}
const pictures = words.pictures?.map(bytes)
const sounds = words.sounds?.map(bytes)
const utf8 = text => new Uint8Array([...text].map(c => c.charCodeAt(0) & 127))

// How many of each kind, and by which letter they are called: `mess:b3` is a block.
const kinds = {
  models: ['CustomModel', 'm', 0.3],
  sounds: ['CustomSound', 's', 0.2],
  items: ['CustomItem', 'i', 1],
  blocks: ['CustomBlock', 'b', 1],
  icons: ['CustomIcon', 'c', 0.2],
  recipes: ['CustomRecipe', 'r', 0.5],
  loot: ['LootChange', '', 0.2],
  land: ['LandAddition', 'l', 0.2],
  mobs: ['CustomMob', 'e', 0.3],
  skins: ['CustomSkin', 'k', 0.1],
  songs: ['CustomSong', 'd', 0.1],
  horns: ['CustomHorn', 'h', 0.1],
  paintings: ['CustomPainting', 'p', 0.2],
  particles: ['CustomParticle', 'q', 0.3],
  enchantments: ['CustomEnchantment', 'n', 0.3],
  menuPictures: ['MenuPicture', 'w', 0.2],
}
const count = kind => Math.ceil(kinds[kind][2] * words.things)
const own = kind => Array.from({ length: count(kind) }, (_, i) => `mess:${kinds[kind][1]}${i}`)

/** The names of its own things, for calls to be about: { item: ['mess:i0', ...], block, entity, ... } */
export const names = !words.things ? {} : { item: [...own('items'), ...own('blocks')], block: own('blocks'), entity: own('mobs'), enchantment: own('enchantments'), menuPicture: own('menuPictures'), particle: own('particles') }

export function things({ rnd, int, pick, chance, value }) {
  // (The first pictures are square; the others are wrong for nearly everything.)
  const picture = () => (chance(0.005) ? pick(pictures) : chance(0.05) ? utf8(pick(['minecraft:item/diamond', 'minecraft:block/magma', 'minecraft:block/none'])) : pictures[int(8)])
  const { geometry, animations, particles, number } = moving({ rnd, int, pick, chance })
  const maybe = (p, make) => (chance(p) ? make() : undefined)
  const between = (from, to) => (chance(0.01) ? pick([-1, NaN, 1e9]) : from + rnd() * (to - from))
  const some = (from, to) => from + int(to - from + 1)
  const several = (from, to, make) => Array.from({ length: some(from, to) }, make)
  const item = () => (chance(0.4) ? pick(names.item) : pick(words.item))
  const block = () => (chance(0.3) ? pick(names.block) : pick(['minecraft:stone', 'minecraft:dirt', 'minecraft:sand', 'minecraft:oak_log', 'minecraft:oak_stairs[facing=west]']))
  const local = kind => pick(own(kind)).slice(5)
  const shown = () => pick(['Thing', 'A long name of a thing that no slot has room for', '§6Gold', 'Ünï "quoted"', 'back\\slash', '日本語'])
  const sound = () => (chance(0.5) ? pick(own('sounds')) : pick(['minecraft:block.bell.use', 'minecraft:entity.cow.hurt']))
  const model = (parts = several(1, 6, () => {
    const at = () => some(-7, 16)
    const [x, y, z] = [at(), at(), at()]
    const size = () => pick([0, 1, 2, 4, 14])
    const sides = ['north', 'east', 'south', 'west', 'up', 'down'].filter(() => chance(0.8))
    const face = () => ({ texture: '#' + pick(['all', 'all', 'side']), ...(chance(0.5) && { uv: [some(0, 8), some(0, 8), some(8, 16), some(8, 16)] }), ...(chance(0.2) && { rotation: pick([90, 180, 270]) }), ...(chance(0.2) && { cullface: pick(['up', 'north']) }) })
    const turned = { origin: [8, 8, 8], axis: pick(['x', 'y', 'z']), angle: pick([-45, -22.5, 22.5, 45]) }
    return { from: [x, y, z], to: [x, y, z].map(v => Math.min(23, v + size())), faces: Object.fromEntries(sides.map(s => [s, face()])), ...(chance(0.3) && { rotation: turned }) }
  })) => JSON.stringify({ ...(chance(0.3) && { ambientocclusion: false }), textures: { particle: '#all' }, elements: parts })
  const drops = () => ({ item: item(), min: some(0, 2), max: some(2, 5), chance: maybe(0.3, () => between(0, 1)) })
  const sides = p => Object.fromEntries(['top', 'bottom', 'front', 'back', 'left', 'right'].map(s => [s, maybe(p, picture)]))
  const traits = () => ({
    description: several(0, 2, shown),
    rarity: value('Rarity', ''),
    burns: pick([0, 0, 100, 20000]),
    composts: pick([0, 0, 0.3, 1]),
    leaves: pick([{ tag: 'nothing' }, { tag: 'item', val: item() }, { tag: 'itself' }]),
    leavesEaten: undefined,
    fireproof: chance(0.2),
  })
  const effects = () => several(0, 3, () => [{ id: pick(words.effect), duration: some(1, 400), amplifier: some(0, 3), particles: chance(0.5) }, between(0, 1)])

  const behaviours = {
    plain: () => undefined,
    food: () => ({ nutrition: some(0, 20), saturation: between(0, 10), eatTicks: some(1, 60), alwaysEdible: chance(0.5), drink: chance(0.3), effects: effects() }),
    tool: () => ({ kind: value('ToolKind', ''), tier: value('ToolTier', ''), durability: maybe(0.5, () => some(1, 3000)), attackDamage: maybe(0.3, () => between(0, 20)), attackSpeed: maybe(0.3, () => between(0.2, 4)), swing: undefined }),
    armour: () => ({ piece: value('ArmourPiece', ''), look: value('ArmourLook', ''), protection: maybe(0.4, () => some(0, 10)), toughness: maybe(0.3, () => between(0, 5)), knockbackResistance: maybe(0.3, () => between(0, 1)), durability: maybe(0.4, () => some(1, 900)), worn: maybe(0.4, () => ({ texture: bytes(words.worn), baby: undefined })), shades: chance(0.2) }),
    held: () => ({ pose: value('HeldPose', ''), lasts: maybe(0.6, () => some(1, 200)), speed: between(0, 1), stages: several(0, 3, () => 0).map((_, i) => ({ after: i * 10 + 1, texture: picture() })), durability: maybe(0.3, () => some(1, 500)) }),
    shield: () => ({ texture: bytes(words.skin), durability: maybe(0.6, () => some(1, 900)), delay: some(0, 20), arc: some(1, 360), stops: between(0, 1), disabled: some(0, 200) }),
  }
  const customItem = name => {
    const tag = pick(['plain', 'plain', ...Object.keys(behaviours)])
    const val = behaviours[tag]()
    const wears = ['tool', 'armour', 'shield'].includes(tag) || val?.durability
    return {
      name,
      displayName: shown(),
      texture: picture(),
      maxStack: wears ? 1 : pick([1, 16, 64, 64, some(1, 64)]),
      handheld: chance(0.3),
      glint: chance(0.2),
      behaviour: val ? { tag, val } : { tag },
      repairedBy: maybe(wears ? 0.4 : 0, () => several(0, 2, item)),
      enchanting: maybe(0.2, () => ({ like: pick(['minecraft:diamond_sword', 'minecraft:bow', 'minecraft:diamond_boots', 'minecraft:book']), value: some(1, 30) })),
      inHand: maybe(0.2, () => ({ texture: maybe(0.5, picture), size: between(0.5, 3), grip: between(0, 1), lean: between(0, 90) })),
      traits: maybe(0.3, traits),
      song: maybe(0.1, () => local('songs')),
    }
  }

  const customBlock = name => {
    const shape = chance(0.4) ? 'cube' : value('BlockShape', '')
    const plain = shape === 'cube'
    const plant = plain && chance(0.15)
    const slots = pick([1, 5, 9, 27, 54])
    const turns = plain && !plant ? value('BlockTurn', '') : 'fixed'
    const properties = several(0, shape !== 'cube' || chance(0.7) ? 0 : 2, () => 0).map((_, i) => ({
      name: ['age', 'lit', 'colour'][i],
      values: several(2, 5, () => 0).map((_, k) => ({ name: String(k), texture: maybe(0.5, picture), ...sides(turns === 'fixed' ? 0.1 : 0), model: maybe(0.1, () => local('models')), light: maybe(0.3, () => some(0, 15)), drops: maybe(0.2, () => several(0, 2, drops)) })),
    }))
    return {
      name,
      displayName: shown(),
      texture: picture(),
      ...sides(['cube', 'slab', 'stairs'].includes(shape) && turns !== 'axis' && !plant ? 0.15 : 0),
      material: value('BlockMaterial', ''),
      hardness: chance(0.1) ? -1 : between(0, 50),
      blastResistance: between(0, 1200),
      light: pick([0, 0, 0, some(0, 15)]),
      needs: value('ToolLevel', ''),
      drops: pick([{ tag: 'itself' }, { tag: 'nothing' }, { tag: 'items', val: drops() }, { tag: 'several', val: several(0, 3, drops) }]),
      turns,
      emitsRedstone: !/plate|button|lever/.test(shape) && chance(0.1),
      fireproof: chance(0.2),
      look: plant || !plain ? 'see-through' : value('BlockLook', ''),
      model: plain ? maybe(0.2, () => local('models')) : undefined,
      shape,
      holds: maybe(plant ? 0 : 0.15, () => ({ slots, opens: slots % 9 === 0 && chance(0.7), takes: maybe(0.4, () => [0]), gives: maybe(0.4, () => [0]) })),
      properties: properties,
      waterlogs: !plain && chance(0.2),
      keepsData: chance(0.2),
      plant: plant ? { growsOn: several(0, 2, () => pick(['minecraft:dirt', '#minecraft:sand', 'minecraft:farmland'])), replaceable: chance(0.3), tall: chance(0.2), boneMeal: maybe(0.3, () => ({ tag: 'another' })) } : undefined,
      growth: properties.length && chance(0.5) ? { property: properties[0].name, oneIn: some(1, 20), light: some(0, 15), boneMeal: chance(0.5) } : undefined,
      itemTexture: maybe(0.2, picture),
      redstoneOnly: ['door', 'trapdoor', 'gate'].includes(shape) && chance(0.4),
      sapling: undefined,
      decays: chance(0.03),
      itemTraits: maybe(0.2, traits),
      fluid: plain && !plant && chance(0.1) ? { pace: some(1, 40), reach: some(1, 8), renews: chance(0.5), hardens: several(0, 2, () => ({ with: pick(['minecraft:water', 'minecraft:lava']), makes: block() })), bucketName: maybe(0.7, shown) } : undefined,
      climbable: ['ladder', 'chain'].includes(shape) && chance(0.7),
      sounds: maybe(0.2, () => ({ breaks: maybe(0.5, sound), places: maybe(0.5, sound), hits: maybe(0.5, sound), steps: maybe(0.5, sound), falls: maybe(0.5, sound), volume: between(0, 4), pitch: between(0.5, 2) })),
      places: plain && !plant && chance(0.1) ? [[0, 1, 0], [1, 0, 0]].slice(0, some(1, 2)) : [],
      seats: maybe(0.1, () => several(1, 2, () => ({ at: { x: rnd(), y: rnd(), z: rnd() }, turned: between(0, 360) }))) ?? [],
    }
  }

  const skin = () => words.skin && bytes(words.skin)
  const gives = { particle: () => pick([local('particles'), ...own('particles'), 'minecraft:flame', 'crit', 'minecraft:dust{color:[1.0,0.0,0.0],scale:1.0}', 'mess:none']), sound: () => (chance(0.9) ? sound() : 'nothing') }
  const shape = () => {
    const { text, names, spots } = geometry()
    return { tag: 'shape', val: { geometry: text, texture: skin(), animations: maybe(0.9, () => animations(names, spots, gives)), head: maybe(0.5, () => names[0]), armour: chance(0.3) } }
  }
  const body = ['root', 'waist', 'head', 'rightArm', 'leftArm', 'rightLeg', 'leftLeg', 'view']
  const forPlayers = () => ({ file: animations(body, [...body, 'rightItem', 'leftItem'], gives, () => pick([number, number, () => 'math.sin(query.anim_time * 90) * 20'])()), instead: [['spin', value('PlainMove', '')]] })

  const make = {
    CustomModel: name => ({ name, model: model(), textures: [['all', pictures[int(6)]], ['side', pictures[int(6)]]] }),
    CustomSound: name => ({ name, files: several(1, 2, () => pick(sounds)), subtitle: maybe(0.5, shown), range: maybe(0.5, () => some(1, 64)), category: value('SoundCategory', ''), long: chance(0.2) }),
    CustomItem: customItem,
    CustomBlock: customBlock,
    CustomIcon: name => ({ name, texture: picture() }),
    CustomRecipe: name => ({
      name,
      input: pick([
        () => ({ tag: 'shaped', val: { pattern: pick([['ab', 'ba'], ['a'], ['aaa', ' b ', ' b ']]), key: [['a', item()], ['b', item()]] } }),
        () => ({ tag: 'shapeless', val: several(1, 9, item) }),
        () => ({ tag: 'cooking', val: { ingredient: item(), stations: [value('CookingStation', '')], cookTicks: some(1, 400), experience: between(0, 5) } }),
        () => ({ tag: 'stonecutting', val: pick(words.item) }),
        () => ({ tag: 'smithing', val: { template: maybe(0.6, item), base: item(), addition: maybe(0.6, item) } }),
        () => ({ tag: 'brewing', val: { bottle: 'minecraft:potion', reagent: item(), potion: maybe(0.5, () => 'minecraft:awkward'), makesPotion: undefined } }),
      ])(),
      output: item(),
      count: chance(0.7) ? 1 : some(1, 9),
    }),
    LootChange: () => ({
      table: pick(['minecraft:blocks/stone', 'minecraft:entities/zombie', 'minecraft:chests/simple_dungeon', 'minecraft:gameplay/fishing']),
      edits: several(1, 2, () => pick([{ tag: 'clear' }, { tag: 'remove-items', val: several(1, 2, item) }, { tag: 'add-pool', val: { minRolls: 1, maxRolls: 2, chance: rnd(), killedByPlayer: chance(0.2), entries: several(1, 3, () => ({ item: pick(words.item), weight: some(1, 9), minCount: 1, maxCount: pick([1, 1, 5]) })) } }])),
    }),
    LandAddition: name => ({ name, dimension: 'minecraft:overworld', biomes: [], part: { tag: 'ore', val: { targets: [{ replaces: pick(['minecraft:stone', 'minecraft:dirt']), block: pick([...names.block, 'minecraft:sand']) }], size: some(1, 32), veins: between(0.1, 10), lowest: -64, highest: some(0, 60), spread: 'even', hidden: rnd() } } }),
    CustomMob: name => ({
      name,
      displayName: shown(),
      madeLike: pick(['minecraft:cow', 'minecraft:zombie', 'minecraft:bee', 'minecraft:slime', 'minecraft:skeleton', 'minecraft:cod', 'minecraft:horse', 'minecraft:villager', 'minecraft:ghast', 'minecraft:spider']),
      look: pick([() => ({ tag: 'same' }), () => ({ tag: 'person', val: skin() }), () => ({ tag: 'slim-person', val: skin() }), shape, shape, shape])(),
      attributes: several(0, 2, () => [pick(['minecraft:max_health', 'minecraft:movement_speed', 'minecraft:scale']), between(0.1, 3)]),
      data: undefined,
      drops: maybe(0.5, () => several(0, 3, drops)),
      experience: maybe(0.5, () => some(0, 50)),
      fireproof: chance(0.2),
      burnsInDaylight: maybe(0.3, () => chance(0.5)),
      sounds: { ambient: maybe(0.3, sound), hurt: maybe(0.3, sound), death: maybe(0.3, sound) },
      spawns: maybe(0.3, () => [{ biomes: ['minecraft:plains'], weight: some(1, 50), min: 1, max: some(1, 4) }]) ?? [],
      egg: maybe(0.6, picture),
    }),
    CustomSkin: name => ({ name, picture: bytes(words.skin), slim: chance(0.5) }),
    CustomSong: name => ({ name, sound: local('sounds'), title: shown(), seconds: maybe(0.5, () => between(1, 100)), comparator: some(0, 15) }),
    CustomHorn: name => ({ name, sound: local('sounds'), title: shown(), seconds: between(1, 10), range: between(1, 256) }),
    CustomPainting: name => ({ name, picture: picture(), ...(n => ({ width: n, height: n }))(some(1, 4)), title: maybe(0.5, shown), author: maybe(0.5, shown), common: chance(0.5) }),
    CustomParticle: name => ({ name, texture: picture(), size: between(0.05, 4), endSize: maybe(0.4, () => between(0, 4)), minLife: some(1, 20), maxLife: some(20, 200), gravity: between(-0.05, 0.1), drag: between(0, 1), spin: between(0, 45), glows: chance(0.5), fades: chance(0.5), file: maybe(0.6, () => utf8(particles())) }),
    MenuPicture: name => ({ name, texture: picture(), left: some(-128, 255), top: some(-128, 255), layer: some(0, 7) }),
    CustomEnchantment: name => ({
      name,
      displayName: shown(),
      maxLevel: some(1, 10),
      fits: several(1, 3, () => (chance(0.3) ? pick(own('items')) : pick(['#minecraft:swords', 'minecraft:bow', '#minecraft:enchantable/armor']))),
      atTable: undefined,
      found: value('EnchantmentFound', ''),
      weight: some(1, 100),
      cost: some(1, 20),
      costPerLevel: some(0, 10),
      costSpan: some(1, 50),
      anvilCost: some(0, 8),
      curse: chance(0.2),
      excludes: maybe(0.3, () => [pick([pick(names.enchantment), 'minecraft:sharpness'])]) ?? [],
      worksIn: [value('EquipmentSlot', '')],
      attributes: several(0, 2, () => ({ attribute: pick(['minecraft:max_health', 'minecraft:attack_damage']), change: value('AttributeChange', ''), amount: between(-1, 4), perLevel: between(0, 2) })),
      effects: undefined,
    }),
  }
  const sway = quickest => ({ reach: between(0, 4), seconds: between(quickest, 60) })
  return {
    ...Object.fromEntries(Object.entries(kinds).map(([kind, [type, letter]]) => [kind, Array.from({ length: count(kind) }, (_, i) => make[type](letter + i))])),
    playerAnimations: [forPlayers()],
    leavesInWind: maybe(0.7, () => ({ calm: sway(0.5), storm: sway(0.5) })),
    plantsInWind: maybe(0.7, () => sway(4)),
    glowingPictures: several(0, 6, () => ({
      picture: pick(['blocks/lava_still', 'blocks/lava_flow', 'blocks/magma', 'blocks/grass_side_carried', 'blocks/stone', 'items/apple', 'entity/cow/cow', 'blocks/none', '../manifest', '']),
      dark: int(256),
      bright: int(256),
    })),
    languages: [{ language: 'de_de', texts: JSON.stringify({ 'item.i0': 'Ding', 'block.b0': 'Block' }) }],
  }
}
