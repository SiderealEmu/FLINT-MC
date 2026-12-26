// One thing after the other of `@minecraft/server`, in a flat world (grass at y -61).
import * as mc from '@minecraft/server'
import { BlockPermutation, BlockVolume, EntityComponentTypes, EquipmentSlot, GameMode, ItemStack, system, world } from '@minecraft/server'
import { check, fails, near, same } from './ground.js'

const over = () => world.getDimension('overworld')
const at = (x, y, z) => ({ x, y, z })

// ----- blocks -----

check('blocks', () => {
  const block = over().getBlock(at(10, -61, 10))
  same(block.typeId, 'minecraft:grass_block')
  same(block.location, at(10, -61, 10), 'its place')
  same([block.isAir, block.isLiquid, block.isValid], [false, false, true], 'what it is')
  same(block.above().typeId, 'minecraft:air', 'above it')
  same(block.below().typeId, 'minecraft:dirt', 'below it')
  same(block.north(2).location, at(10, -61, 8), 'to the north')
  block.above().setType('minecraft:stone')
  same(over().getBlock(at(10, -60, 10)).typeId, 'minecraft:stone', 'what was put there')
  same(block.above().center(), { x: 10.5, y: -59.5, z: 10.5 }, 'its middle')
})
check('block states', () => {
  const block = over().getBlock(at(11, -60, 10))
  block.setPermutation(BlockPermutation.resolve('minecraft:oak_stairs', { weirdo_direction: 2, upside_down_bit: true }))
  same(block.typeId, 'minecraft:oak_stairs')
  same(block.permutation.getState('weirdo_direction'), 2, 'where it looks')
  same(block.permutation.getState('upside_down_bit'), true, 'whether it stands on its head')
  block.setPermutation(block.permutation.withState('upside_down_bit', false))
  same(block.permutation.getAllStates().upside_down_bit, false, 'its state then')
  same(block.permutation.matches('minecraft:oak_stairs', { weirdo_direction: 2 }), true, 'that it matches')
  same(block.permutation.getState('minecraft:corner'), 'none', 'what nobody said of it')
  same(BlockPermutation.resolve('minecraft:chest').getState('minecraft:cardinal_direction'), 'north', 'which way a chest looks')
  same(BlockPermutation.resolve('minecraft:oak_log', { pillar_axis: 'x' }).type.id, 'minecraft:oak_log', 'a log')
  fails(() => BlockPermutation.resolve('minecraft:no_such_block'), 'a block that is not there')
  fails(() => BlockPermutation.resolve('minecraft:oak_log').withState('nothing', 1), 'a state that is not there')
})
check('blocks of its own', () => {
  const block = over().getBlock(at(12, -60, 10))
  block.setPermutation(BlockPermutation.resolve('ground:lamp', { 'ground:lit': true, 'ground:charge': 2 }))
  same(block.typeId, 'ground:lamp')
  same(block.permutation.getState('ground:lit'), true, 'whether it is lit')
  same(block.permutation.getState('ground:charge'), 2, 'what nobody sees of it')
  same(block.getComponent('ground:lamp').customComponentParameters.params, { most: 3 }, 'what its component says')
})
check('many blocks', () => {
  const volume = new BlockVolume(at(14, -60, 10), at(16, -58, 12))
  same(over().fillBlocks(volume, 'minecraft:glass').getCapacity?.() ?? 27, 27, 'how many')
  same(over().getBlock(at(15, -59, 11)).typeId, 'minecraft:glass', 'the one in the middle')
  same(over().containsBlock(volume, { includeTypes: ['minecraft:glass'] }), true, 'that there is glass')
  same([...over().getBlocks(volume, { includeTypes: ['minecraft:glass'] }).getBlockLocationIterator()].length, 27, 'what is found')
  over().fillBlocks(volume, 'minecraft:air', { blockFilter: { includeTypes: ['minecraft:glass'] } })
  same(over().getBlock(at(15, -59, 11)).isAir, true, 'that it is gone')
  same([volume.getSpan(), volume.isInside(at(15, -59, 11))], [at(3, 3, 3), true], 'the volume')
})
check('a chest', () => {
  const block = over().getBlock(at(18, -60, 10))
  block.setType('minecraft:chest')
  const { container } = block.getComponent('minecraft:inventory')
  same([container.size, container.emptySlotsCount], [27, 27], 'its size')
  container.setItem(3, new ItemStack('minecraft:apple', 5))
  same(container.getItem(3).amount, 5, 'the apples')
  const left = container.addItem(new ItemStack('minecraft:apple', 2))
  same([left, container.getItem(3).amount], [undefined, 7], 'with two more')
  container.moveItem(3, 5, container)
  same([container.getItem(3), container.getItem(5).typeId], [undefined, 'minecraft:apple'], 'moved')
  const slot = container.getSlot(5)
  slot.amount = 4
  slot.nameTag = 'Lunch'
  same([container.getItem(5).amount, container.getItem(5).nameTag], [4, 'Lunch'], 'by its slot')
  container.clearAll()
  same(container.emptySlotsCount, 27, 'emptied')
})
check('a sign', () => {
  const block = over().getBlock(at(20, -60, 10))
  block.setType('minecraft:standing_sign')
  const sign = block.getComponent('minecraft:sign')
  sign.setText('Hello\nthere')
  same(sign.getText(), 'Hello\nthere', 'its text')
  sign.setTextDyeColor(mc.DyeColor.Red)
  same(sign.getTextDyeColor(), 'Red', 'its colour')
})
check('highest blocks and rays', () => {
  same(over().getTopmostBlock({ x: 30, z: 30 }).location.y, -61, 'the ground')
  same(over().getBlockFromRay({ x: 30.5, y: -50, z: 30.5 }, { x: 0, y: -1, z: 0 }).block.location, at(30, -61, 30), 'what is below')
  same(over().getBlockFromRay({ x: 30.5, y: -50, z: 30.5 }, { x: 0, y: 1, z: 0 }, { maxDistance: 10 }), undefined, 'what is above')
  same(over().heightRange, { min: -64, max: 320 }, 'its height')
})

// ----- items -----

check('items', () => {
  const sword = new ItemStack(mc.ItemTypes.get('minecraft:diamond_sword'))
  sword.nameTag = '§bIce'
  sword.setLore(['cold', 'very'])
  same([sword.nameTag, sword.getLore(), sword.amount, sword.maxAmount, sword.isStackable], ['§bIce', ['cold', 'very'], 1, 1, false], 'the sword')
  const enchantable = sword.getComponent('minecraft:enchantable')
  enchantable.addEnchantment({ type: mc.EnchantmentTypes.get('sharpness'), level: 3 })
  same([enchantable.getEnchantment('sharpness').level, enchantable.hasEnchantment('fire_aspect')], [3, false], 'how sharp')
  same(enchantable.getEnchantments().map(one => one.type.id), ['sharpness'], 'its enchantments')
  const durability = sword.getComponent('durability')
  same(durability.maxDurability, 1561, 'how long it lasts')
  durability.damage = 11
  const copy = sword.clone()
  same([copy.getComponent('durability').damage, copy.nameTag, copy.getLore().length], [11, '§bIce', 2], 'its copy')
  same([sword.isStackableWith(copy), new ItemStack('minecraft:apple').isStackableWith(new ItemStack('minecraft:apple', 3))], [false, true], 'what can lie together')
  sword.setDynamicProperty('ground:owner', 'Alex')
  same([sword.getDynamicProperty('ground:owner'), copy.getDynamicProperty('ground:owner')], ['Alex', undefined], 'what it keeps')
  sword.lockMode = 'slot'
  sword.keepOnDeath = true
  same([sword.lockMode, sword.keepOnDeath], ['slot', true], 'that it stays')
  fails(() => new ItemStack('minecraft:nothing_at_all'), 'an item that is not there')
})
check('items of its own', () => {
  const wand = new ItemStack('ground:wand')
  same([wand.typeId, wand.maxAmount, wand.type.id], ['ground:wand', 1, 'ground:wand'], 'the wand')
  same(wand.getComponent('durability').maxDurability, 50, 'how long it lasts')
  same(wand.getComponent('minecraft:cooldown').cooldownTicks, 20, 'its rest')
  same(new ItemStack('ground:lamp', 9).amount, 9, 'a block as an item')
})
check('names that differ', () => {
  for (const id of ['minecraft:web', 'minecraft:brick_block', 'minecraft:golden_rail', 'minecraft:snow_layer', 'minecraft:mob_spawner', 'minecraft:waterlily']) {
    const block = over().getBlock(at(22, -60, 10))
    block.setType(id)
    same(block.typeId, id, 'the block')
    same(new ItemStack(id).typeId, id, 'the item')
  }
  over().getBlock(at(22, -60, 10)).setType('minecraft:air')
})

// ----- mobs -----

check('mobs', () => {
  const cow = over().spawnEntity('minecraft:cow', { x: 40.5, y: -60, z: 40.5 })
  same([cow.typeId, cow.isValid, cow.dimension.id], ['minecraft:cow', true, 'minecraft:overworld'], 'the cow')
  same(over().getEntities({ type: 'minecraft:cow', location: cow.location, maxDistance: 2 }).length, 1, 'how many there are')
  cow.nameTag = 'Berta'
  same(over().getEntities({ name: 'Berta' })[0]?.id, cow.id, 'who is found by the name')
  cow.addTag('mine')
  same([cow.hasTag('mine'), cow.getTags(), over().getEntities({ tags: ['mine'] }).length], [true, ['mine'], 1], 'its tags')
  cow.removeTag('mine')
  same(cow.hasTag('mine'), false, 'its tag')
  const health = cow.getComponent('minecraft:health')
  same([health.currentValue, health.effectiveMax, health.defaultValue], [10, 10, 10], 'its health')
  health.setCurrentValue(4)
  same(health.currentValue, 4, 'its health then')
  health.resetToMaxValue()
  same(health.currentValue, 10, 'its health at last')
  cow.addEffect('speed', 200, { amplifier: 1, showParticles: false })
  same([cow.getEffect('speed').amplifier, cow.getEffects().length], [1, 1], 'its effect')
  cow.removeEffect('speed')
  same(cow.getEffect('speed'), undefined, 'its effect then')
  cow.setDynamicProperty('ground:milk', 3)
  cow.setDynamicProperty('ground:home', at(1, 2, 3))
  same([cow.getDynamicProperty('ground:milk'), cow.getDynamicProperty('ground:home'), cow.getDynamicPropertyIds().length], [3, at(1, 2, 3), 2], 'what it keeps')
  cow.teleport({ x: 42.5, y: -60, z: 40.5 }, { rotation: { x: 0, y: 90 } })
  same([cow.location.x, cow.getRotation().y], [42.5, 90], 'where it is')
  near(cow.getViewDirection().x, -1, 'where it looks')
  same(cow.getComponent('minecraft:type_family').hasTypeFamily('cow'), true, 'its family')
  same(over().getEntities({ families: ['cow'], location: cow.location, maxDistance: 3 }).length, 1, 'who is found by the family')
  same(over().getEntities({ excludeTypes: ['minecraft:cow'], excludeFamilies: ['player'], location: cow.location, maxDistance: 3 }).length, 0, 'who else there is')
  same(cow.matches({ type: 'cow' }), true, 'that it matches')
  cow.clearVelocity()
  cow.applyImpulse({ x: 0, y: 0.5, z: 0 })
  near(cow.getVelocity().y, 0.5, 'how fast it goes')
  same(cow.applyDamage(3), true, 'that it was hurt')
  same(health.currentValue, 7, 'what is left')
  cow.remove()
  same([cow.isValid, over().getEntities({ name: 'Berta' }).length], [false, 0], 'that it is gone')
})
check('mobs of its own', () => {
  const mole = over().spawnEntity('ground:mole', { x: 45.5, y: -60, z: 40.5 })
  same(mole.typeId, 'ground:mole')
  same(mole.getComponent(EntityComponentTypes.Health).effectiveMax, 12, 'its health')
  same([mole.getProperty('ground:mood'), mole.getProperty('ground:dug')], ['calm', 2], 'how it is')
  mole.setProperty('ground:dug', 5)
  same(mole.getProperty('ground:dug'), 5, 'how far it dug')
  mole.triggerEvent('ground:grow')
  same([mole.getComponent('health').effectiveMax, mole.getProperty('ground:mood'), mole.hasTag('grown')], [40, 'cross', true], 'when it grew')
  same(mole.getComponent('type_family').hasTypeFamily('large'), true, 'its family then')
  mole.kill()
})
check('things that lie about', async () => {
  const thing = over().spawnItem(new ItemStack('minecraft:emerald', 3), { x: 50.5, y: -59, z: 40.5 })
  same([thing.typeId, thing.getComponent('minecraft:item').itemStack.amount], ['minecraft:item', 3], 'what it is')
  thing.remove()
  const arrow = over().spawnEntity('minecraft:arrow', { x: 50.5, y: -50, z: 40.5 })
  arrow.getComponent('minecraft:projectile').shoot({ x: 0, y: 1, z: 0 })
  same(arrow.getVelocity().y > 0.5, true, 'that it flies')
  arrow.remove()
  await system.waitTicks(1)
  same(arrow.isValid, false, 'that it is gone')
})

// ----- players -----

check('players', player => {
  same([player.typeId, player.name, player.isValid, world.getAllPlayers().length, world.getPlayers({ name: 'Alex' }).length], ['minecraft:player', 'Alex', true, 1, 1], 'who there is')
  same(player.id, world.getEntity(player.id).id, 'who has that id')
  const { container } = player.getComponent('inventory')
  same(container.size, 36, 'what they can hold')
  container.setItem(player.selectedSlotIndex, new ItemStack('minecraft:torch', 12))
  same(container.getItem(player.selectedSlotIndex).amount, 12, 'what they hold')
  const worn = player.getComponent('minecraft:equippable')
  same(worn.getEquipment(EquipmentSlot.Mainhand).typeId, 'minecraft:torch', 'what is in the hand')
  worn.setEquipment(EquipmentSlot.Head, new ItemStack('minecraft:golden_helmet'))
  same(worn.getEquipment('Head').typeId, 'minecraft:golden_helmet', 'what is on the head')
  worn.setEquipment('Head', undefined)
  worn.setEquipment('Mainhand')
  same([worn.getEquipment('Head'), container.getItem(player.selectedSlotIndex)], [undefined, undefined], 'what is there then')
  same(player.getGameMode(), GameMode.Survival, 'the game mode')
  player.setGameMode(GameMode.Creative)
  same(player.getGameMode(), 'Creative', 'the game mode then')
  player.setGameMode('Survival')
  player.resetLevel()
  player.addLevels(3)
  player.addExperience(4)
  same([player.level, player.xpEarnedAtCurrentLevel], [3, 4], 'the experience')
  player.resetLevel()
  player.addEffect('night_vision', 400)
  same(player.getEffect('minecraft:night_vision').typeId, 'night_vision', 'what they see by')
  player.removeEffect('night_vision')
  player.onScreenDisplay.setTitle('Hello', { fadeInDuration: 0, stayDuration: 20, fadeOutDuration: 0, subtitle: 'there' })
  player.onScreenDisplay.setActionBar({ rawtext: [{ text: 'and ' }, { translate: 'item.apple.name' }] })
  player.playSound('random.orb', { volume: 0.5, pitch: 2 })
  player.setSpawnPoint({ dimension: over(), x: 0, y: -60, z: 0 })
  same([player.getSpawnPoint().x, player.getSpawnPoint().dimension.id], [0, 'minecraft:overworld'], 'the spawn point')
  player.setSpawnPoint()
  player.setDynamicProperty('ground:coins', 17)
  same(player.getDynamicProperty('ground:coins'), 17, 'what is kept')
  player.startItemCooldown('wand', 10)
  same(player.getItemCooldown('wand') > 0, true, 'the rest')
  same(typeof player.clientSystemInfo.platformType, 'string', 'the device')
  same(player.inputPermissions.movementEnabled, true, 'that they may walk')
})

// ----- the world -----

check('scores', player => {
  const board = world.scoreboard
  if (board.getObjective('points')) board.removeObjective('points')
  const points = board.addObjective('points', 'Points')
  points.setScore(player, 5)
  same(points.addScore(player, 3), 8, 'the points')
  same([points.getScore(player), player.scoreboardIdentity.displayName, points.hasParticipant(player)], [8, 'Alex', true], 'whose they are')
  points.setScore('nobody', 1)
  same(points.getScores().map(({ score }) => score).sort(), [1, 8], 'all of them')
  board.setObjectiveAtDisplaySlot(mc.DisplaySlotId.Sidebar, { objective: points })
  same(board.getObjectiveAtDisplaySlot('Sidebar').objective.id, 'points', 'what is shown')
  points.removeParticipant('nobody')
  same(points.getParticipants().length, 1, 'who has some')
  board.clearObjectiveAtDisplaySlot('Sidebar')
  same([board.removeObjective('points'), board.getObjective('points')], [true, undefined], 'that it is gone')
})
check('what the world keeps', () => {
  world.setDynamicProperty('ground:round', 4)
  world.setDynamicProperty('ground:name', 'moor')
  same([world.getDynamicProperty('ground:round'), world.getDynamicProperty('ground:name'), world.getDynamicProperty('ground:none')], [4, 'moor', undefined], 'it')
  same(world.getDynamicPropertyIds().filter(id => id.startsWith('ground:')).sort(), ['ground:name', 'ground:round'], 'the names')
  world.setDynamicProperty('ground:round')
  world.setDynamicProperty('ground:name')
  same(world.getDynamicProperty('ground:round'), undefined, 'what was taken away')
})
check('time and weather', () => {
  world.setTimeOfDay(6000)
  same(world.getTimeOfDay(), 6000, 'the time')
  world.setAbsoluteTime(24000 * 3 + 500)
  same([world.getDay(), world.getTimeOfDay(), world.getAbsoluteTime()], [3, 500, 72500], 'the day')
  world.setTimeOfDay(1000)
  over().setWeather(mc.WeatherType.Clear)
  same(over().getWeather(), 'Clear', 'the weather')
})
check('game rules', () => {
  const before = world.gameRules.keepInventory
  world.gameRules.keepInventory = !before
  same(world.gameRules.keepInventory, !before, 'keepInventory')
  world.gameRules.keepInventory = before
  world.gameRules.randomTickSpeed = 5
  same(world.gameRules.randomTickSpeed, 5, 'randomTickSpeed')
  world.gameRules.randomTickSpeed = 3
})
check('commands', () => {
  same(over().runCommand('setblock 24 -60 10 minecraft:oak_stairs ["weirdo_direction"=1,"upside_down_bit"=true]').successCount, 1, 'setblock')
  same(over().getBlock(at(24, -60, 10)).permutation.getState('weirdo_direction'), 1, 'what stands there')
  over().runCommand('fill 24 -60 10 24 -60 10 air')
  same(over().getBlock(at(24, -60, 10)).isAir, true, 'that it is gone')
  over().runCommand('summon pig "Rosa" 60 -60 40')
  const [rosa] = over().getEntities({ type: 'minecraft:pig', name: 'Rosa' })
  same(rosa?.nameTag, 'Rosa', 'the pig')
  rosa.runCommand('tag @s add seen')
  same(rosa.hasTag('seen'), true, 'its tag')
  over().runCommand('effect @e[type=pig,r=100,x=60,y=-60,z=40] speed 10 1 true')
  same(rosa.getEffect('speed')?.amplifier, 1, 'its speed')
  over().runCommand('execute as @e[family=pig] at @s run setblock ~ ~3 ~ stone')
  same(over().getBlock(at(60, -57, 40)).typeId, 'minecraft:stone', 'what is over it')
  over().runCommand('kill @e[type=pig]')
  same(over().runCommand('testfor @e[type=pig,tag=nobody]').successCount, 0, 'that nobody is there')
})
check('structures', () => {
  over().getBlock(at(30, -60, 10)).setType('minecraft:gold_block')
  over().getBlock(at(31, -60, 10)).setType('minecraft:iron_block')
  const made = world.structureManager.createFromWorld('ground:pair', over(), at(30, -60, 10), at(31, -60, 10))
  same(made.size, at(2, 1, 1), 'its size')
  same(made.getBlockPermutation(at(1, 0, 0)).type.id, 'minecraft:iron_block', 'what is in it')
  world.structureManager.place('ground:pair', over(), at(34, -60, 10))
  same([34, 35].map(x => over().getBlock(at(x, -60, 10)).typeId), ['minecraft:gold_block', 'minecraft:iron_block'], 'what it put there')
  world.structureManager.place('ground:pair', over(), at(38, -60, 10), { rotation: mc.StructureRotation.Rotate180 })
  same([38, 39].map(x => over().getBlock(at(x, -60, 10)).typeId), ['minecraft:iron_block', 'minecraft:gold_block'], 'turned round')
  same(world.structureManager.getWorldStructureIds().includes('ground:pair'), true, 'that it is known')
  world.structureManager.delete('ground:pair')
  same(world.structureManager.get('ground:pair'), undefined, 'that it is gone')
})
check('a structure that came with the add-on', () => {
  const corner = world.structureManager.get('ground:corner')
  same(corner.size, at(3, 1, 1), 'its size')
  same(corner.getBlockPermutation(at(0, 0, 0)).getState('ground:charge'), 2, 'a state of a block of its own')
  world.structureManager.place('ground:corner', over(), at(40, -60, 14))
  same(over().getBlock(at(40, -60, 14)).permutation.getState('ground:lit'), true, 'that the lamp is lit')
  same(over().runCommand('testforblock 41 -60 14 chest').successCount, 1, 'the chest')
  // (What is in it is rolled when somebody looks.)
  same(over().getBlock(at(41, -60, 14)).getComponent('inventory').container.contains(new ItemStack('minecraft:diamond')), true, 'what is in the chest')
})
check('features', () => {
  same(over().placeFeature('ground:lamp_on_stone', at(44, -60, 14)), true, 'that there is room for it')
  same([-60, -59].map(y => over().getBlock(at(44, y, 14)).typeId), ['minecraft:stone', 'ground:lamp'], 'what it is')
  same(over().getBlock(at(44, -59, 14)).permutation.getState('ground:charge'), 1, 'its state')
  same(over().placeFeature('ground:one_lamp', at(46, -60, 14)), false, 'that it does not stand on grass')
  fails(() => over().placeFeature('ground:one_lamp', at(46, -60, 14), true), 'one without room')
  fails(() => over().placeFeature('ground:nothing', at(46, -60, 14), true), 'one that is not there')
  same(over().placeFeature('ground:corner', at(48, -60, 14)), true, 'one that is a structure')
  same(over().placeFeature('minecraft:oak_tree_feature', at(52, -60, 14)), true, "one of the game's")
  same(over().getBlock(at(52, -60, 14)).typeId, 'minecraft:oak_log', 'the tree')
  same(over().placeFeatureRule('ground:lamps', at(56, -60, 14)), true, 'a rule')
  same(over().getBlock(at(56, -40, 8)).typeId, 'minecraft:stone', 'what the rule put there')
})
/** How many blocks there are of each kind that is no air. */
const kinds = (from, to) => {
  const all = {}
  for (const where of new BlockVolume(from, to).getBlockLocationIterator()) {
    const { typeId, permutation } = over().getBlock(where)
    const name = typeId === 'ground:lamp' ? `${typeId} ${permutation.getState('ground:charge')}` : typeId
    if (typeId !== 'minecraft:air') all[name] = (all[name] ?? 0) + 1
  }
  return Object.fromEntries(Object.entries(all).sort())
}
check('structures of many pieces', () => {
  // A den, two passages on either side of it, and what is at their ends.
  const all = { 'ground:lamp 0': 1, 'ground:lamp 2': 4, 'minecraft:gold_block': 2, 'minecraft:mud_bricks': 8, 'minecraft:oak_stairs': 1, 'minecraft:stone': 3, 'minecraft:stone_bricks': 1 }
  const { min } = world.structureManager.placeJigsaw('ground:dens', 'ground:middle', 2, over(), at(20, -30, -20))
  same(min, at(20, -30, -20), 'where it begins')
  same(kinds(at(8, -32, -32), at(32, -31, -8)), all, 'what is there')
  // (On Bedrock and on Java alike, it is all one lower than that.)
  same(over().getBlock(at(20, -31, -20)).permutation.getState('upside_down_bit'), true, 'how its stairs are')
  fails(() => world.structureManager.placeJigsaw('ground:nothing', 'ground:middle', 2, over(), at(20, -30, -20)), 'a pool that is not there')
  world.structureManager.placeJigsawStructure('ground:dens', over(), at(-20, 0, -20))
  same(kinds(at(-44, 98, -44), at(-20, 99, -20)), all, 'one that says itself how high it is')
  over().runCommand('fill -44 98 -44 -20 99 -20 air')
  same(over().runCommand('place jigsaw ground:dens ground:middle 1 -20 -30 20').successCount, 1, 'that commands know it')
  same(kinds(at(-29, -32, 11), at(-11, -31, 29)), { ...all, 'ground:lamp 2': 2, 'minecraft:mud_bricks': 4 }, 'one with a single passage on either side')
})
check('loot', () => {
  const [found] = world.getLootTableManager().generateLootFromTable(world.getLootTableManager().getLootTable('loot_tables/trove.json'))
  same([found.typeId, found.amount], ['minecraft:diamond', 3], 'the trove')
})
check('particles, sounds and explosions', async () => {
  over().spawnParticle('minecraft:heart_particle', { x: 0, y: -58, z: 0 })
  over().playSound('random.explode', { x: 0, y: -58, z: 0 })
  over().getBlock(at(44, -60, 10)).setType('minecraft:dirt')
  over().createExplosion({ x: 44.5, y: -59.5, z: 10.5 }, 2, { breaksBlocks: true })
  await system.waitTicks(2)
  same(over().getBlock(at(44, -60, 10)).isAir, true, 'that the earth is gone')
})
check('time that passes', async () => {
  const start = system.currentTick
  await system.waitTicks(3)
  same(system.currentTick - start, 3, 'three ticks')
  let count = 0
  const id = system.runInterval(() => count++, 2)
  await system.waitTicks(7)
  system.clearRun(id)
  same(count, 3, 'every other tick')
  await system.waitTicks(4)
  same(count, 3, 'once it was ended')
  let sum = 0
  await new Promise(resolve => {
    system.runJob((function* () {
      for (let i = 0; i < 100; i++) {
        sum += i
        yield
      }
      resolve()
    })())
  })
  same(sum, 4950, 'what the job made')
})
check('dimensions', () => {
  same(['overworld', 'nether', 'the_end'].map(id => world.getDimension(id).id), ['minecraft:overworld', 'minecraft:nether', 'minecraft:the_end'], 'all')
  same(mc.DimensionTypes.getAll().length >= 3, true, 'that there are three')
  same(over().getBiome(at(0, -60, 0)).id, 'minecraft:plains', 'the biome')
  // (The add-on's own has all of the Nether.)
  const { x, z } = world.getDimension('nether').calculateClosestBiomeFromSeed(at(40, 64, 40), 'ground:warren')
  same(Math.abs(x - 40) < 65 && Math.abs(z - 40) < 65, true, 'where its own biome is')
  same(over().calculateClosestBiomeFromSeed(at(0, 64, 0), 'minecraft:desert'), undefined, 'a biome that is nowhere')
  fails(() => over().calculateClosestBiomeFromSeed(at(0, 64, 0), 'ground:nothing'), 'no biome')
})
check('what there is', () => {
  same(mc.BlockTypes.get('minecraft:stone').id, 'minecraft:stone', 'a block')
  same(mc.EntityTypes.get('minecraft:cow').id, 'minecraft:cow', 'a mob')
  same(mc.EffectTypes.get('speed').getName(), 'speed', 'an effect')
  same([mc.TicksPerSecond, mc.TicksPerDay, mc.Direction.Up, mc.Difficulty.Hard], [20, 24000, 'Up', 'Hard'], 'some values')
  same(world.getDifficulty().length > 3, true, 'how hard it is')
})
