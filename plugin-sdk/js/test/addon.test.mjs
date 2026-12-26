// How a Bedrock add-on is read (scripts/addon): what needs no server for it.
import assert from 'node:assert/strict'
import { register } from 'node:module'
import test from 'node:test'

const rulesFor = (mob, conditions) => ({ 'minecraft:spawn_rules': { description: { identifier: `minecraft:${mob}` }, conditions } })
const bringing = (often, min_size, max_size, ...tags) => ({
  'minecraft:weight': { default: often }, 'minecraft:herd': { min_size, max_size }, 'minecraft:biome_filter': { any_of: tags.map(value => ({ test: 'has_biome_tag', value })) },
})
// (The server reads the files, and here nobody asks it to.)
const files = {
  'models/entity/cow.geo.json': { 'geometry.cow.v1.8:geometry.box': { bones: [{ name: 'horn' }] } },
  'models/mobs.json': { 'geometry.box': { bones: [{ name: 'all' }] } },
  'textures/item_texture.json': { texture_data: { apple: { textures: 'textures/items/apple' }, bread: { textures: 'textures/items/bread' } } },
  'textures/terrain_texture.json': {
    texture_data: { bale_side: { textures: 'textures/blocks/bale_side' }, wood: { textures: ['textures/blocks/oak', 'textures/blocks/birch'] }, plain: { textures: 'textures/blocks/plain' }, lamp: { textures: 'textures/blocks/lamp' } },
  },
  'texts/en_US.lang': '\uFEFFitem.apple.name=Apple\t#\r\ngui.done=Done\ntile.planks.oak.name=Oak Planks\nui.left=%d left\n',
  'textures/flipbook_textures.json': [{ flipbook_texture: 'textures/blocks/lamp', atlas_tile: 'lamp', ticks_per_frame: 3 }],
  'blocks.json': { bale: { textures: { up: 'plain', down: 'plain', side: 'bale_side' }, sound: 'grass' }, slab: { textures: 'plain' }, stone: { textures: 'plain' } },
  'sounds/sound_definitions.json': {
    sound_definitions: {
      'mob.pig.say': { sounds: [{ name: 'sounds/mob/pig/say1' }, 'sounds/mob/pig/say2'], subtitle: 'subtitles.entity.pig.ambient' }, 'mob.pig.step': { sounds: ['sounds/mob/pig/step1'] },
      'mob.cow.say': { sounds: ['sounds/mob/cow/say1'] }, 'random.pop': { sounds: ['sounds/random/pop'] },
    },
  },
  'sounds.json': { entity_sounds: { entities: { cow: { events: { ambient: 'mob.cow.say', hurt: { sound: 'mob.cow.say', pitch: 2 } } } } } },
  'entity/pig.entity.json': { 'minecraft:client_entity': { description: { identifier: 'minecraft:pig', textures: { default: 'textures/entity/pig/pig_v3' }, geometry: { default: 'geometry.pig' } } } },
  'behavior_pack/entities/cow.json': {
    'minecraft:entity': {
      components: { 'minecraft:health': { value: 10, max: 10 }, 'minecraft:type_family': { family: ['cow'] }, 'minecraft:loot': { table: 'loot_tables/entities/cow.json' } },
      component_groups: { grown: { 'minecraft:movement': { value: 0.25 }, 'minecraft:experience_reward': { on_death: 'query.last_hit_by_player ? 1 : 0' } } },
      events: { 'minecraft:entity_spawned': { add: { component_groups: ['grown'] } } },
    },
  },
  'biomes_client.json': { biomes: { default: { water_surface_color: '#44AFF5' }, 'minecraft:plains': { water_surface_color: '#44AFF5', fog_identifier: 'minecraft:fog_plains' }, 'minecraft:forest': { water_surface_color: '#1E97F2', fog_identifier: 'minecraft:fog_forest' }, 'minecraft:the_end': { fog_identifier: 'minecraft:fog_the_end' }, 'minecraft:desert': { water_surface_color: '#32A598', fog_identifier: 'minecraft:fog_plains' } } },
  'biomes/plains.client_biome.json': { 'minecraft:client_biome': { components: { 'minecraft:water_appearance': { surface_color: '#44AFF5' }, 'minecraft:fog_appearance': { fog_identifier: 'minecraft:fog_plains' } } } },
  'biomes/forest.client_biome.json': { 'minecraft:client_biome': { components: { 'minecraft:water_appearance': { surface_color: '#1E97F2' }, 'minecraft:fog_appearance': { fog_identifier: 'minecraft:fog_forest' }, 'minecraft:biome_music': { music_definition: 'forest' } } } },
  'biomes/the_end.client_biome.json': { 'minecraft:client_biome': { components: { 'minecraft:fog_appearance': { fog_identifier: 'minecraft:fog_the_end' } } } },
  'fogs/plains_fog_setting.json': { 'minecraft:fog_settings': { distance: { water: { fog_end: 60, fog_color: '#44AFF5', render_distance_type: 'fixed' } } } },
  'fogs/the_end_fog_setting.json': { 'minecraft:fog_settings': { distance: { air: { fog_start: 0.92, fog_end: 1, fog_color: '#0B080C', render_distance_type: 'render' } } } },
  'behavior_pack/biomes/forest.biome.json': { 'minecraft:biome': { components: { 'minecraft:climate': { temperature: 0.7, downfall: 0.8 }, 'minecraft:village_type': { type: 'default' }, 'minecraft:tags': { tags: ['forest'] } } } },
  'behavior_pack/trading/economy_trades/farmer_trades.json': {
    tiers: [
      { total_exp_required: 0, groups: [{ num_to_select: 2, trades: [{ wants: [{ item: 'minecraft:wheat', quantity: 20 }], gives: [{ item: 'minecraft:emerald' }] }] }] },
      { total_exp_required: 10, trades: [{ wants: [{ item: 'minecraft:emerald' }], gives: [{ item: 'minecraft:pumpkin_pie', quantity: 4 }] }] },
    ],
  },
  'behavior_pack/spawn_rules/cow.json': rulesFor('cow', [
    { ...bringing(8, 2, 3, 'plains'), 'minecraft:brightness_filter': { min: 7, max: 15 } },
    { ...bringing(4, 2, 3, 'taiga'), 'minecraft:brightness_filter': { min: 7, max: 15 } },
    bringing(6, 4, 4, 'mooshroom_island'),
  ]),
  'behavior_pack/loot_tables/entities/fish.json': { pools: [{ rolls: 1, entries: [{ type: 'item', name: 'minecraft:fish' }] }] },
}
const nothing = [
  'export const name = () => "marsh"; export const [packs, picture, png, bedrockItem, bedrockBlock, kept, keep, gamePicture] = Array(8).fill(() => undefined)',
  'export const javaItem = id => id.replace("minecraft:porkchop_raw", "minecraft:porkchop"); export const javaBlock = (id, states) => (id.includes("nothing") ? undefined : id + (states === "{}" ? "[usual=true]" : "[java=true]"))',
  'export const [functions, unnamed, types, events] = [{}, [], {}, []]; export const version = ""; export const now = () => 0; export const set = () => {}',
  // (Some files of the game's.)
  'export const javaHas = path => ["worldgen/template_pool/village/plains/houses", "structure/trail_ruins/tower/one_room_1", "loot_table/archaeology/trail_ruins_common", "loot_table/chests/shipwreck_supply", "loot_table/entities/cod", "loot_table/entities/slime", "loot_table/entities/zombified_piglin"].includes(path)',
  'export const mobUsual = (mob, attribute) => ({ "minecraft:cow": { "minecraft:max_health": 10, "minecraft:movement_speed": 0.2, "minecraft:scale": 1 } })[mob]?.[attribute]',
  'export const mobHas = (mob, what) => what === "spawns" && mob !== "minecraft:villager"',
  'export const gameSpawns = () => [["minecraft:cow", "minecraft:plains", 10, 4, 4], ["minecraft:cow", "minecraft:taiga", 10, 4, 4], ["minecraft:cow", "minecraft:river", 1, 1, 1], ["minecraft:pig", "minecraft:plains", 9, 4, 4]]',
  // (The add-on's files, and what of the game's pictures they stand for.)
  'export const javaPotion = number => ["water", "mundane", "long_mundane", "thick", "awkward", "night_vision"][number]',
  'export const gameReady = paths => { globalThis.asked = paths }',
  'export const read = path => new TextEncoder().encode(globalThis.packed?.[path] ?? "")',
  'export const bedrockHasPicture = name => ["blocks/planks_oak", "items/bread", "items/apple", "blocks/stone", "entity/pig/pig_v3"].includes(name)',
  'export const javaPictures = (...given) => { globalThis.swaps?.push(given.map(one => (one.buffer ? [...one] : one))); return given[0].startsWith("ui/") ? [] : [`minecraft/${given[0]}.png`] }',
  'export const packFile = (bedrock, name, path) => { if (!(path in globalThis.packed)) throw new Error(path) }',
  'export const javaSound = name => ({ "mob.pig.say": "minecraft:entity.pig.ambient", "mob.pig.step": "minecraft:entity.pig.step", "mob.cow.say": "minecraft:entity.cow.ambient" })[name]',
  'export const javaKeys = english => english.map(text => ({ Apple: ["item.minecraft.apple", "color.apple"], Done: ["gui.done"], "Oak Planks": ["block.minecraft.oak_planks"], "%d left": ["left"] })[text] ?? [])',
  `const game_ = ${JSON.stringify(files)}`,
  'export const game = path => (game_[path] ? new TextEncoder().encode(typeof game_[path] === "string" ? game_[path] : JSON.stringify(game_[path])) : undefined)',
].join(';')
const hook = `export const resolve = (what, about, next) => (what.startsWith('flint:') ? { url: 'data:text/javascript,${encodeURIComponent(nothing)}', shortCircuit: true } : next(what, about))`
register(`data:text/javascript,${encodeURIComponent(hook)}`)
const { biomesByDimension, biomesOf, biomesWith } = await import('../scripts/addon/biomes.js')
const { Blocks } = await import('../scripts/addon/blocks.js')
const { lineOf, translated } = await import('../scripts/addon/api/commands.js')
const { own } = await import('../scripts/addon/api/core.js')
const { Addon, title, versionOf } = await import('../scripts/addon/files.js')
const { GameLooks, madeIn, onSide, pathsOf } = await import('../scripts/addon/game-looks.js')
const { filesFor, Game } = await import('../scripts/addon/game.js')
const { Jigsaws } = await import('../scripts/addon/jigsaws.js')
const { looseJson } = await import('../scripts/addon/json.js')
const { landOf, likeOf } = await import('../scripts/addon/land.js')
const { Loot } = await import('../scripts/addon/loot.js')
const { Look } = await import('../scripts/addon/looks.js')
const { molang, holds } = await import('../scripts/addon/molang.js')
const { movement, variablesOf } = await import('../scripts/addon/moves.js')
const { Mobs } = await import('../scripts/addon/mobs.js')
const { Names } = await import('../scripts/addon/names.js')
const { withOwn } = await import('../scripts/addon/nbt.js')
const { gameBiomes, ownBiomes } = await import('../scripts/addon/own-biomes.js')
const { Particles } = await import('../scripts/addon/particles.js')
const { MolangVariableMap, particleText } = await import('../scripts/addon/api/particles.js')
const { levelsOf, Trades } = await import('../scripts/addon/trades.js')
const { coversGround, cross, elementsOf, geometries, shapesOf, sideAfter, tooLarge, turns } = await import('../scripts/addon/shapes.js')

test('JSON as Bedrock reads it', () => {
  assert.deepEqual(looseJson('\uFEFF{ // what\n "a": [1, 2,], /* , } */ "b": "// no, }", }'), { a: [1, 2], b: '// no, }' })
  assert.deepEqual(looseJson('{"a": 1}'), { a: 1 })
  assert.throws(() => looseJson('{ a: 1 }'))
  assert.equal(title('ruby_sword'), 'Ruby Sword')
  assert.equal(versionOf([1, 2, 3]), '1.2.3')
  assert.equal(versionOf('1.2.3-beta'), '1.2.3-beta')
})

test('conditions and numbers', () => {
  const ask = (what, [state]) => (what === 'block_state' ? { 'marsh:lit': true, 'marsh:level': 3, 'minecraft:block_face': 'up' }[state] : undefined)
  for (const [text, is] of [
    ["q.block_state('marsh:lit') == true", true],
    ["query.block_state('marsh:lit')", true],
    ["!q.block_state('marsh:lit')", false],
    ["q.block_state('marsh:level') >= 3 && q.block_state('minecraft:block_face') == 'up'", true],
    ["q.block_state('minecraft:block_face') == 'east' || q.block_state('minecraft:block_face') == 'west'", false],
    ["(q.block_state('marsh:level') + 1) * 2 == 8", true],
    ["q.block_state('marsh:none') ?? 1", true],
  ]) assert.equal(holds(text, ask), is, text)
  assert.equal(molang('Math.Random(1, 3)'), 2)
  assert.equal(molang('query.last_hit_by_player ? 5 : 0', () => 1), 5)
  assert.equal(molang(7), 7)
  assert.throws(() => molang("q.block_state('x'"), /lacks a \)/)
})

test('movements ask for what Flint knows', () => {
  const bones = [{ name: 'body', rotation: [90, 0, 0] }, { name: 'Leg0' }]
  const variables = variablesOf({
    initialize: ['v.far = 40;'],
    pre_animation: ['variable.swing = math.cos(query.modified_distance_moved * 38.17) * v.far; v.more = v.more + query.delta_time;', 'v.odd = { 1 };'],
  })
  const notes = []
  const moved = (rotation, bone = 'leg0', more) => movement({ bones: { [bone]: { rotation }, tail: { rotation: [1, 1, 1] } }, ...more }, bones, variables, { note: why => notes.push(why) })
  const formula = text => moved([text, 0, 0]).bones.Leg0.rotation[0]
  assert.equal(formula('variable.swing'), 'math.cos(query.modified_distance_moved * 38.17) * 40')
  assert.equal(formula('v.swing * query.standing_scale + 3'), 3)
  assert.equal(formula('query.is_sitting ? 45 : -20'), -20)
  assert.equal(formula('query.is_baby ? 45 : -20'), 'query.is_baby ? 45 : (-20)')
  assert.equal(formula('variable.more * 90 + q.anim_time'), '(query.life_time * 90) + query.anim_time')
  assert.equal(formula('variable.none ?? 7'), 7)
  assert.equal(formula('math.sin(variable.attack_time * 180) * -60'), 'math.sin(math.min(query.anim_time / 0.3, 1) * 180) * (-60)')
  assert.equal(formula("query.is_item_name_any('slot.weapon.mainhand', 'minecraft:bow') ? 1 : 2"), 2)
  assert.equal(formula("query.get_equipped_item_name == 'bow' ? 1 : 2"), 2)
  assert.equal(formula('query.modified_move_speed / variable.gliding_speed_value'), 'query.modified_move_speed')
  assert.deepEqual(moved(['12 - this', '-this', 0], 'body').bones.body.rotation, [-78, -0, 0])
  assert.deepEqual(Object.keys(moved([0, 0, 0]).bones), ['Leg0'])
  assert.deepEqual(moved({ '0.0': [0, 0, 0], 0.5: { pre: [1, 'v.odd', 2], lerp_mode: 'catmullrom' } }).bones.Leg0.rotation, { '0.0': [0, 0, 0], 0.5: { pre: [1, 0, 2], lerp_mode: 'catmullrom' } })
  assert.deepEqual(notes, [])
  assert.equal(moved([true, 0, 0]), undefined)
  assert.equal(moved(['math.triangle_wave(1, 2)', 0, 0]), undefined)
  assert.equal(notes.length, 2)
  assert.equal(moved([0, 0, 0], 'body', { anim_time_update: 'query.modified_distance_moved' }).anim_time_update, 'query.modified_distance_moved')
})

const face = { uv: [0, 0], uv_size: [16, 16] }
const one = (cubes, more) => ({ description: { texture_width: 16, texture_height: 16 }, bones: [{ name: 'all', pivot: [0, 0, 0], ...more, cubes }] })
const picture = side => side

test('boxes stand where Bedrock draws them', () => {
  // (In its files x runs the other way.)
  const { elements, uneven } = elementsOf(one([{ origin: [2, 0, -8], size: [4, 8, 2], uv: { north: face, east: face } }]), picture)
  assert.equal(uneven, 0)
  assert.deepEqual(elements[0].from, [2, 0, 0])
  assert.deepEqual(elements[0].to, [6, 8, 2])
  assert.deepEqual(Object.keys(elements[0].faces).sort(), ['east', 'north'])
})

test('a block turned by quarters stays straight', () => {
  const chair = one([{ origin: [-8, 0, 6], size: [16, 16, 2], uv: { north: face, south: face } }])
  const at = degrees => elementsOf(chair, picture, { rotation: [0, degrees, 0] }).elements[0]
  assert.deepEqual([at(0).from, at(0).to], [[0, 0, 14], [16, 16, 16]])
  assert.deepEqual([at(90).from, at(90).to], [[14, 0, 0], [16, 16, 16]])
  assert.deepEqual([at(180).from, at(180).to], [[0, 0, 0], [16, 16, 2]])
  assert.equal(at(90).rotation, undefined)
  assert.equal(at(90).faces.west.texture, '#north')
  assert.equal(sideAfter(turns([0, 180, 0]).map(Math.round), 'north')[0], 'south')
})

test('what leans is turned round one line', () => {
  const box = { origin: [-6, 9, 5], size: [12, 9, 1], uv: { north: face } }
  const { elements, uneven } = elementsOf(one([box], { pivot: [0, 9, 6], rotation: [-22.5, 0, 0] }), picture)
  assert.equal(uneven, 0)
  assert.equal(elements[0].rotation.axis, 'x')
  assert.equal(Math.abs(elements[0].rotation.angle), 22.5)
  assert.equal(elementsOf(one([box], { rotation: [20, 30, 40] }), picture).uneven, 1)
})

test('what is no block any more', () => {
  const box = (from, to) => [{ from, to, faces: {} }]
  assert.equal(tooLarge(box([0, 0, 0], [16, 16, 16])), undefined)
  assert.match(tooLarge(box([-10, 0, 0], [26, 16, 16])), /36 sixteenths/)
  assert.match(tooLarge(box([0, 18, 0], [16, 24, 16])), /outside its own place/)
  assert.equal(tooLarge(cross('#a')), undefined)
  assert.equal(coversGround(box([0, 0, 0], [16, 2, 16])), true)
  assert.equal(coversGround([...box([0, 0, 0], [16, 2, 8]), ...box([0, 0, 8], [15, 2, 16])]), false)
})

test('a mob looks as its render controllers say', () => {
  const about = {
    geometry: { default: 'geometry.toad', fat: 'geometry.toad.fat' },
    textures: { default: 'a', red: 'b', green: 'c' },
    materials: { default: 'entity_emissive' },
    scripts: { pre_animation: ["t.kind = q.property('marsh:kind');", 'v.kind = t.kind == "spotted" ? 1 : 0;'.replaceAll('"', "'")] },
    render_controllers: [{ 'controller.render.other': 'query.is_baby' }, 'controller.render.toad'],
  }
  const controller = {
    arrays: { textures: { 'Array.skins': ['Texture.red', 'Texture.green'] } },
    geometry: 'query.variant > 2 ? Geometry.fat : Geometry.default',
    textures: ['Array.skins[v.kind]'],
    materials: [{ '*': 'Material.default' }],
    part_visibility: [{ '*': true }, { 'bag*': 'query.is_chested' }, { Head: '!query.is_sleeping' }],
  }
  const controllers = new Map([['controller.render.toad', controller]])
  const look = (components, properties) => new Look(about, controllers, components, properties)
  const spotted = look({ 'minecraft:variant': { value: 3 } }, { 'marsh:kind': { type: 'enum', values: ['plain', 'spotted'], default: 'spotted' } })
  assert.deepEqual([spotted.shape, spotted.pictures, spotted.material], ['geometry.toad.fat', ['c', 'a'], 'entity_emissive'])
  const plain = look({}, undefined)
  assert.deepEqual([plain.shape, plain.pictures[0]], ['geometry.toad', 'b'])

  const bones = [{ name: 'waist', neverRender: true, cubes: [1] }, { name: 'head', parent: 'waist', cubes: [2] }, { name: 'bag1', cubes: [3] }, { name: 'buckle', parent: 'bag1', cubes: [4] }]
  assert.deepEqual(plain.seen(bones).map(({ name, cubes }) => [name, cubes]), [['waist', undefined], ['head', [2]]])
  assert.equal(look({ 'minecraft:is_chested': {} }).seen(bones).length, 4)
})

test('boxes that lie do not turn what hangs on their bone', () => {
  const file = { 'geometry.toad': { bones: [{ name: 'body', pivot: [0, 6, 0], bind_pose_rotation: [90, 0, 0], cubes: [{ size: [1, 2, 3] }] }, { name: 'head', parent: 'body' }] } }
  const [body, lies, head] = geometries({ resources: [], all: () => [['', file]] }).get('geometry.toad').bones
  assert.deepEqual([body.rotation, body.cubes, head.parent], [undefined, undefined, 'body'])
  assert.deepEqual([lies.parent, lies.rotation, lies.pivot, lies.cubes.length], ['body', [90, 0, 0], [0, 6, 0], 1])
})

test('commands of Bedrock as those of Java', () => {
  own.addon = { names: { id: 'marsh', item: id => id.replace('chop_raw', 'chop'), own: new Map([['marsh:lamp', 'marsh:lamp']]), mobs: new Map() }, states: new Map(), note: () => {} }
  own.running = true
  for (const [theirs, ours] of [
    ['/say hi', 'say hi'],
    ['give @p porkchop_raw 3', 'give @p minecraft:porkchop 3'],
    ['give @a[r=5,m=c] stone', 'give @a[gamemode=creative,distance=..5] minecraft:stone 1'],
    ['effect @s speed 10 1 true', 'effect give @s minecraft:speed 10 1 true'],
    ['effect @a clear', 'effect clear @a'],
    ['xp 3L @s', 'experience add @s 3 levels'],
    ['tp @s ~ ~5 ~', 'tp @s ~ ~5 ~'],
    ['setblock ~ ~-1 ~ stone', 'setblock ~ ~-1 ~ minecraft:stone[usual=true]'],
    ['setblock 1 2 3 oak_log ["pillar_axis"="x"] destroy', 'setblock 1 2 3 minecraft:oak_log[java=true] destroy'],
    ['fill 0 0 0 1 1 1 air replace light_block', 'fill 0 0 0 1 1 1 minecraft:air[usual=true] replace minecraft:light_block'],
    ['kill @e[type=!player,rm=2]', 'kill @e[type=!minecraft:player,distance=2..]'],
    ['execute as @a at @s if block ~ ~-1 ~ gold_block run say gold', 'execute as @a at @s if block ~ ~-1 ~ minecraft:gold_block run say gold'],
  ]) assert.equal(translated(theirs), ours, theirs)
  assert.throws(() => translated('setblock ~ ~ ~ nothing_like_it'), /there is no block/)
  // In a function the blocks are named when there are some, and what Java's commands cannot do goes back to the add-on.
  own.running = false
  assert.equal(lineOf('# a note'), '')
  assert.equal(lineOf('setblock ~ ~ ~ oak_log ["pillar_axis"="x"]'), 'setblock ~ ~ ~ \x01minecraft:oak_log {"pillar_axis":"x"}\x02')
  assert.equal(lineOf('fill 0 0 0 1 1 1 air replace light_block'), 'fill 0 0 0 1 1 1 \x01minecraft:air {}\x02 replace \x01minecraft:light_block\x02')
  assert.match(lineOf('scriptevent marsh:x hi'), /^marsh:marsh-deed f\d+$/)
  assert.match(lineOf('execute as @a run scriptevent marsh:x hi'), /^execute as @a run marsh:marsh-deed f\d+$/)
})

test('what its movements give off', () => {
  const mobs = Object.create(Mobs.prototype)
  const notes = []
  const animations = {
    'animation.toad.hop': { loop: true, animation_length: 1, bones: { leg: { rotation: [10, 0, 0] } }, particle_effects: { '0.5': { effect: 'dust', locator: 'toe', pre_effect_script: 'variable.many = variable.much * 2; variable.x = query.nobody_knows; nonsense(' } }, sound_effects: { '0.0': [{ effect: 'step' }, { effect: 'gone' }], '0.5': { effect: 'mob.toad.plop', locator: 'nowhere' } } },
    'animation.toad.bite': { animation_length: 0.5, bones: { leg: { rotation: [0, 0, 5] } }, sound_effects: { '0.0': { effect: 'step' } } },
    'animation.toad.blink': { loop: true, animation_length: 1, particle_effects: { '0.2': { effect: 'dust' } } },
  }
  const controllers = { 'controller.animation.toad.bites': { states: { default: {}, bites: { animations: ['bite', 'look'], particle_effects: [{ effect: 'dust', locator: 'LEG' }], sound_effects: [{ effect: 'step' }] }, other: { animations: ['hop'], sound_effects: [{ effect: 'step' }] } } } }
  Object.assign(mobs, {
    addon: { note: text => notes.push(text), try: (what, make) => make() },
    movement: full => animations[full],
    controllers: new Map(Object.entries(controllers)),
    particles: { id: id => (id === 'toad:dust' ? 'toad:dust' : undefined) },
    sounds: { id: id => (id.startsWith('mob.toad.') ? `toad:${id.replaceAll('.', '_')}` : undefined) },
  })
  const look = {
    animations: { walk: 'animation.toad.hop', bite: 'animation.toad.bite', blink: 'animation.toad.blink' },
    animation_controllers: [{ bites: 'controller.animation.toad.bites' }],
    scripts: { initialize: ['variable.much = 3;'], animate: ['blink'] },
    particle_effects: { dust: 'toad:dust' },
    sound_effects: { step: 'mob.toad.step' },
  }
  const { 'animation.t.walk': walk, 'animation.t.attack': bite, 'animation.t.idle': idle } = mobs.movements('t', 'toad:toad', look, [{ name: 'leg', locators: { toe: [0, 0, 0] } }])
  const step = { effect: 'toad:mob_toad_step' }
  // (What nobody knows is left out, a script's numbers are worked out, and what always plays goes along.)
  assert.deepEqual(walk.particle_effects, { '0.5': [{ effect: 'toad:dust', locator: 'toe', pre_effect_script: 'variable.many = 6; variable.x = 0' }], '0.2': [{ effect: 'toad:dust' }] })
  assert.deepEqual(walk.sound_effects, { '0.0': [step], '0.5': [{ effect: 'toad:mob_toad_plop' }] })
  assert.deepEqual(idle.particle_effects, { '0.2': [{ effect: 'toad:dust' }] })
  // (And what begins with a state of a controller comes as the animation begins that it plays.)
  assert.deepEqual([bite.particle_effects, bite.sound_effects], [{ '0.0': [{ effect: 'toad:dust', locator: 'LEG' }] }, { '0.0': [step, step] }])
})

test('its particles, and what scripts tell them', () => {
  const file = (identifier, texture) => ({ particle_effect: { description: { identifier, basic_render_parameters: { texture } } } })
  const files = [['a.json', file('marsh:Glitter', 'textures/particle/glitter')], ['b.json', file('minecraft:basic_flame_particle')], ['c.json', file('other:ring')], ['d.json', file('marsh:bare', 'nowhere')], ['e.json', {}]]
  const notes = []
  const particles = new Particles({ resources: [], all: () => files, note: text => notes.push(text), picture: path => (path === 'nowhere' ? undefined : path) }, new Names('marsh'))
  const found = particles.all
  assert.deepEqual([...found].map(([id, { name, texture }]) => [id, name, texture]), [['marsh:glitter', 'glitter', 'textures/particle/glitter'], ['other:ring', 'other_ring', 'textures/particle/particles']])
  assert.deepEqual(JSON.parse(found.get('marsh:glitter').file), files[0][1])
  assert.equal(notes.length, 1)
  // What its mobs give off: only that is needed when no script and no function asks for others.
  assert.deepEqual(['marsh:Glitter', 'marsh:nothing', 'minecraft:heart_particle', 'minecraft:redstone_wire_dust_particle'].map(id => particles.id(id)), ['marsh:glitter', undefined, 'minecraft:heart', 'minecraft:dust{color:[1.0,0.0,0.0],scale:1.0}'])
  assert.deepEqual(particles.used.map(one => one.name), ['glitter'])

  own.addon = { particles: new Map([['marsh:glitter', 'marsh:glitter']]) }
  const told = new MolangVariableMap()
  assert.equal(particleText('marsh:Glitter', told), 'marsh:glitter')
  told.setColorRGB('variable.color', { red: 1, green: 0.5, blue: 0 })
  told.setSpeedAndDirection('v.way', 2, { x: 0, y: 1, z: -0.5 })
  told.setFloat('variable.Many', 3)
  assert.equal(particleText('marsh:glitter', told), 'marsh:glitter{variables:{"color.r":1.0,"color.g":0.5,"color.b":0.0,"way.speed":2.0,"way.direction_x":0.0,"way.direction_y":1.0,"way.direction_z":-0.5,"many":3.0}}')
  assert.equal(particleText('marsh:nothing'), undefined)
  assert.equal(particleText('minecraft:heart_particle', told), 'minecraft:heart')
  assert.equal(particleText('minecraft:redstone_wire_dust_particle'), 'minecraft:dust{color:[1.0,0.0,0.0],scale:1.0}')
  assert.equal(particleText('minecraft:redstone_wire_dust_particle', told), 'minecraft:dust{color:[1.0,0.5,0.0],scale:1.0}')
})

test('pictures of blocks that move', () => {
  const lists = {
    'textures/terrain_texture.json': { lamp: { textures: 'textures/blocks/lamp' }, planks: { textures: ['textures/blocks/planks'] }, odd: { textures: 'textures/blocks/odd' } },
  }
  const heights = { 'textures/blocks/lamp': 48, 'textures/blocks/odd': 40 }
  const blocks = new Blocks({
    resources: [{ folder: '' }],
    known: new Set(['textures/flipbook_textures.json']),
    merged: path => lists[path] ?? {},
    json: () => [{ atlas_tile: 'lamp', ticks_per_frame: 6, frames: [0, 2, 9, 1] }, { atlas_tile: 'odd' }, null],
    game: { block: short => (short === 'magma' ? 'textures/blocks/magma' : undefined), flip: short => (short === 'magma' ? { blend_frames: false } : undefined) },
    picture: (path, how) => `${path} ${how}`,
    sized: (path, how) => ({ png: `${path} ${how}`, width: 16, height: heights[path] ?? 32 }),
  })
  const seen = (...tiles) => {
    blocks.moves = undefined
    return [...tiles.map(tile => blocks.picture(blocks.file(tile), 'first', 512).split(' ')[1]), blocks.moves]
  }
  assert.deepEqual(seen('planks'), ['first', undefined])
  assert.deepEqual(seen('planks', 'lamp'), ['first', 'column', { ticks: 6, blend: true, order: [0, 2, 1] }])
  assert.deepEqual(seen('odd'), ['first', undefined])
  assert.deepEqual(seen('magma', 'lamp'), ['column', 'column', { ticks: 1, blend: false, order: [] }], "the game's own, and the first has the say")
})

test("what an add-on names and does not bring is the game's", () => {
  for (const [name, files, skip] of [
    ['geometry.cow.v1.8', ['cow']],
    ['geometry.cow.v2', ['cow.v2', 'cow']],
    ['geometry.cow.baby', ['baby_cow', 'cow']],
    ['geometry.cow.warm', ['cow.warm']],
    ['geometry.zombie.husk.v1.8', ['husk']],
    ['animation.humanoid.move', ['humanoid']],
    ['controller.render.cow.v3', ['cow.v3', 'cow'], 2],
  ]) assert.deepEqual(filesFor(name, skip), files, name)
  const game = new Game()
  assert.deepEqual(game.shape('geometry.cow.v1.8').bones.map(bone => bone.name), ['all', 'horn'])
  assert.equal(game.shape('geometry.cow.v9'), undefined)
  assert.equal(game.shape('../etc'), undefined)
  assert.equal(game.item('apple'), 'textures/items/apple')
  assert.equal(game.block('stone'), undefined)
  assert.equal(game.animation('animation.cow.walk'), undefined)
})

/** An add-on of these files, as far as the land asks for it. */
const addonOf = files => {
  const notes = []
  const pack = { folder: 'pack/', below: (folder, ending = '.json') => Object.keys(files).filter(path => path.startsWith(`${folder}/`) && path.endsWith(ending)) }
  return {
    notes, behaviours: [pack],
    note: text => notes.push(text),
    all: (packs, folder) => pack.below(folder).map(path => [path, files[path]]),
    try(what, make) {
      try {
        return make()
      } catch (error) {
        notes.push(`${what}: ${error.message}`)
        return undefined
      }
    },
  }
}
const namesOf = (own = {}) => Object.assign(new Names('cool'), { own: new Map(Object.entries(own)) })

test("biomes by Bedrock's names and tags", () => {
  const tag = value => ({ test: 'has_biome_tag', value })
  assert.deepEqual(biomesOf(tag('swamp')), ['minecraft:swamp'])
  assert.deepEqual(biomesOf({ test: 'is_biome', value: 'swampland' }), ['minecraft:swamp'])
  assert.deepEqual(biomesOf({ any_of: [tag('swamp'), tag('mangrove_swamp')] }).sort(), ['minecraft:mangrove_swamp', 'minecraft:swamp'])
  assert.ok(!biomesOf({ all_of: [tag('forest'), { test: 'has_biome_tag', operator: '!=', value: 'birch' }] }).includes('minecraft:birch_forest'))
  assert.deepEqual(biomesOf(tag('no_such_tag')), [])
  assert.deepEqual(biomesByDimension([{ any_of: [tag('the_end'), tag('desert')] }]).map(([dimension]) => dimension).sort(), ['minecraft:overworld', 'minecraft:the_end'])
  assert.ok(biomesWith(['ocean']).includes('minecraft:deep_ocean'))
})

test("the game's features by Java's names", () => {
  assert.equal(likeOf('minecraft:oak_tree_feature'), 'minecraft:oak')
  assert.equal(likeOf('minecraft:random_oak_tree_with_vines_feature'), 'minecraft:oak')
  assert.equal(likeOf('minecraft:mega_jungle_tree_feature'), 'minecraft:mega_jungle_tree')
  assert.equal(likeOf('minecraft:nothing_feature'), undefined)
})

test('features and the rules that place them', () => {
  const feature = (kind, id, rest) => ({ [`minecraft:${kind}`]: { description: { identifier: id }, ...rest } })
  const rule = (id, places, distribution, value = 'swamp') => feature('feature_rules', id, { description: { identifier: id, places_feature: places }, conditions: { placement_pass: 'surface_pass', 'minecraft:biome_filter': { test: 'has_biome_tag', value } }, distribution })
  const y = 'query.has_biome_tag(\'desert\') ? 0 : query.heightmap(variable.worldx, variable.worldz)'
  const addon = addonOf({
    'features/reeds.json': feature('single_block_feature', 'cool:reeds', { places_block: { name: 'cool:reed', states: { 'cool:age': 3 } } }),
    'features/many.json': feature('weighted_random_feature', 'cool:many', { features: [['cool:reeds', 3], ['cool:gone', 1], ['minecraft:oak_tree_feature', 1]] }),
    'features/round.json': feature('sequence_feature', 'cool:round', { features: ['cool:round'] }),
    'features/hut.json': feature('structure_template_feature', 'cool:hut', { structure_name: 'cool:hut' }),
    'features/cave.json': feature('cave_carver_feature', 'cool:cave', {}),
    'features/ruby.json': feature('ore_feature', 'cool:ruby', { count: 4, places_block: 'cool:ruby_ore', may_replace: ['minecraft:stone'] }),
    'feature_rules/many.json': rule('cool:many_rule', 'cool:many', { iterations: 2, x: 0, y, z: 0 }),
    'feature_rules/cave.json': rule('cool:cave_rule', 'cool:cave', { iterations: 1 }),
    'feature_rules/ruby.json': rule('cool:ruby_rule', 'cool:ruby', { iterations: 5, y: { distribution: 'uniform', extent: [0, 20] } }),
    'feature_rules/far.json': rule('cool:far', 'cool:reeds', { iterations: 1 }, 'no_such_tag'),
    'structures/cool/hut.mcstructure': true,
  })
  const states = new Map([['cool:reed', { turnsBy: 'fixed', offset: 0, shape: 'cube', properties: [{ state: 'cool:age', property: 'age', values: [0, 3], names: ['0', '3'] }], traits: [] }]])
  const { land, files, feature: named, featurerule } = landOf(addon, namesOf({ 'cool:reed': 'cool:reed', 'cool:ruby_ore': 'cool:ruby_ore' }), states, path => `of ${path}`)
  const made = Object.fromEntries(files.map(({ path, contents }) => [path.replace('cool/worldgen/feature/', ''), contents]))
  assert.deepEqual(JSON.parse(made['reeds.json']), { type: 'flint:addon', 'minecraft:single_block_feature': { places_block: 'cool:reed[age=3]' } })
  assert.deepEqual(JSON.parse(made['many.json'])['minecraft:weighted_random_feature'].features, [['cool:reeds', 3], ['minecraft:oak', 1]])
  assert.equal(JSON.parse(made['hut.json'])['minecraft:structure_template_feature'].structure_name, 'cool:addon/cool/hut')
  assert.equal(made['cool/structure/addon/cool/hut.nbt'], 'of pack/structures/cool/hut.mcstructure')
  const { biomes, distribution } = JSON.parse(made['rule/many_rule.json'])['minecraft:feature_rules']
  assert.deepEqual(biomes, ['minecraft:swamp'])
  assert.match(distribution.y, /^query\.is_biome\('minecraft:desert'\) \?/)
  // An ore that no formula places is one as any plugin's.
  assert.deepEqual(land.map(({ name, part }) => [name, Object.keys(part)[0]]).sort(), [['g_many_rule', 'surface'], ['ruby_rule', 'ore']])
  assert.deepEqual([named('cool:reeds'), named('minecraft:oak_tree_feature'), named('cool:cave'), featurerule('cool:many_rule')], ['cool:reeds', 'minecraft:oak', undefined, 'cool:rule/many_rule'])
  const told = addon.notes.join('\n')
  for (const word of [/cave\.json: Flint does not know features of the kind minecraft:cave_carver_feature/, /round\.json: .*none of the features/, /far\.json: none of the biomes/]) assert.match(told, word)
})

test('loot tables as files of a data pack', () => {
  const item = (name, more) => ({ type: 'item', name, ...more })
  const addon = addonOf({
    'loot_tables/chests/hut.json': {
      pools: [
        { rolls: { min: 1, max: 3 }, entries: [item('cool:reed', { weight: 3, functions: [{ function: 'set_count', count: { min: 2, max: 4 } }, { function: 'looting_enchant' }] }), item('cool:gone'), { type: 'empty', weight: 2 }] },
        { rolls: 1, conditions: [{ condition: 'random_chance', chance: 0.25 }], entries: [{ type: 'loot_table', name: 'loot_tables/more.json' }] },
      ],
    },
    'loot_tables/more.json': { pools: [{ rolls: 1, entries: [{ type: 'loot_table', name: 'loot_tables/chests/hut.json' }, item('minecraft:stick', { functions: [{ function: 'enchant_with_levels', levels: 5 }] })] }] },
  })
  const loot = new Loot(addon, namesOf({ 'cool:reed': 'cool:reed' }))
  assert.equal(loot.named('loot_tables/chests/hut.json'), 'cool:addon/chests/hut')
  assert.equal(loot.named('loot_tables/chests/none.json'), undefined)
  const [more, hut] = loot.files.map(({ contents }) => JSON.parse(contents).pools)
  assert.deepEqual(hut[0], {
    rolls: { type: 'minecraft:uniform', min: 1, max: 3 },
    entries: [{ type: 'minecraft:item', name: 'cool:reed', weight: 3, modifier: [{ type: 'minecraft:set_count', count: { type: 'minecraft:uniform', min: 2, max: 4 } }] }, { type: 'minecraft:empty', weight: 2 }],
  })
  assert.deepEqual(hut[1], { rolls: 1, entries: [{ type: 'minecraft:loot_table', value: 'cool:addon/more', weight: 1 }], condition: { type: 'minecraft:random_chance', chance: 0.25 } })
  // (A table that names the one it is in is left out of it.)
  assert.deepEqual(more[0].entries.map(({ name }) => name), ['minecraft:stick'])
})

test('loot of mobs, and of the game\'s own', () => {
  const pool = (name, more, about) => ({ pools: [{ rolls: 1, entries: [{ type: 'item', name, ...more }], ...about }] })
  const killed = { condition: 'killed_by_player' }
  const addon = addonOf({
    'loot_tables/entities/zombie_pigman.json': pool('cool:reed', { functions: [{ function: 'looting_enchant', count: { min: 0, max: 1 } }, { function: 'furnace_smelt', conditions: [{ condition: 'entity_properties', entity: 'this', properties: { on_fire: true } }] }] }, { conditions: [killed, { condition: 'random_chance_with_looting', chance: 0.02, looting_multiplier: 0.01 }] }),
    'loot_tables/entities/slime.json': pool('minecraft:wool', { functions: [{ function: 'minecraft:set_data_from_color_index' }] }),
    // (As the game has it.)
    'loot_tables/entities/fish.json': { pools: [{ entries: [{ name: 'minecraft:fish', type: 'item' }], rolls: 1 }] },
    'loot_tables/troll.json': { pools: [{ rolls: 1, conditions: [killed, { condition: 'random_chance', chance: 0.5 }], entries: [{ type: 'loot_table', name: 'loot_tables/chests/shipwrecksupply.json' }] }] },
    'loot_tables/chests/hut.json': pool('minecraft:stick', undefined, { conditions: [killed] }),
  })
  addon.game = new Game()
  const loot = new Loot(addon, namesOf({ 'cool:reed': 'cool:reed' }), ['loot_tables/troll.json'])
  for (const path of loot.tables.keys()) loot.named(path)
  loot.overGames()
  const file = path => JSON.parse(loot.files.find(one => one.path === `${path}.json`).contents)
  const game = loot.files.map(({ path }) => path).filter(path => path.startsWith('minecraft/'))
  assert.deepEqual(game, ['minecraft/loot_table/entities/zombified_piglin.json', 'minecraft/loot_table/entities/slime.json'])
  assert.deepEqual(file('minecraft/loot_table/entities/zombified_piglin'), { type: 'minecraft:entity', pools: [{ rolls: 1, entries: [{ type: 'minecraft:loot_table', value: 'cool:addon/entities/zombie_pigman' }] }] })
  assert.equal(file('minecraft/loot_table/entities/slime').pools[0].condition.predicate['minecraft:type_specific/cube_mob'].size, 1)
  const [pigman] = file('cool/loot_table/addon/entities/zombie_pigman').pools
  assert.deepEqual(pigman.condition.terms.map(term => term.type), ['minecraft:killed_by_player', 'minecraft:random_chance_with_enchanted_bonus'])
  assert.deepEqual(pigman.condition.terms[1].enchanted_chance, { type: 'minecraft:linear', base: 0.03, per_level_above_first: 0.01 })
  const [more, smelt] = pigman.entries[0].modifier
  assert.deepEqual(more, { type: 'minecraft:enchanted_count_increase', enchantment: 'minecraft:looting', count: { type: 'minecraft:uniform', min: 0, max: 1 } })
  assert.deepEqual(smelt.condition, { type: 'minecraft:entity_properties', entity: 'this', predicate: { 'minecraft:flags': { is_on_fire: true } } })
  assert.equal(file('cool/loot_table/addon/entities/slime').pools[0].entries[0].children.length, 16)
  // One that a mob drops from, and one that fills a chest, where nobody was killed.
  const troll = file('cool/loot_table/addon/troll')
  assert.deepEqual([troll.type, troll.pools[0].condition.terms.map(term => term.type), troll.pools[0].entries[0].value], ['minecraft:entity', ['minecraft:killed_by_player', 'minecraft:random_chance'], 'minecraft:chests/shipwreck_supply'])
  assert.deepEqual(file('cool/loot_table/addon/chests/hut'), { type: 'minecraft:chest', pools: [{ rolls: 1, entries: [{ type: 'minecraft:item', name: 'minecraft:stick', weight: 1 }] }] })
})

test('what merchants sell', () => {
  const buy = (item, price, more) => ({ wants: [{ item: 'minecraft:emerald', quantity: price }], gives: [{ item, ...more }] })
  const farmer = structuredClone(files['behavior_pack/trading/economy_trades/farmer_trades.json'])
  farmer.tiers[1].trades.push({ ...buy('cool:reed', { min: 2, max: 3 }), max_uses: -1, trader_exp: 4, reward_exp: false })
  const addon = addonOf({
    'trading/economy_trades/farmer_trades.json': farmer,
    // (As the game has it, and one that nobody trades by any more.)
    'trading/economy_trades/butcher_trades.json': {},
    'trading/farmer_trades.json': farmer,
    'trading/pedlar.json': {
      tiers: [
        {
          groups: [
            { num_to_select: 1, trades: [buy('cool:reed', 2), buy('minecraft:stick', 1, { quantity: { min: 1, max: 5 } }), { ...buy('cool:reed', 1), max_uses: 0 }] },
            { trades: [{ wants: [{ item: 'minecraft:emerald', price_multiplier: 0.2 }, { item: 'minecraft:book' }], gives: [{ item: 'minecraft:book', functions: [{ function: 'enchant_book_for_trading', base_cost: 6 }] }] }] },
          ],
        },
        { trades: [{ wants: [{ item: 'minecraft:potion:5' }], gives: [{ choice: [{ item: 'cool:reed' }, { item: 'minecraft:arrow', quantity: 5, functions: [{ function: 'set_potion', id: 'long_nightvision' }] }] }] }] },
        { total_exp_required: -1, trades: [buy('minecraft:map', 9, { functions: [{ function: 'exploration_map', destination: 'monument' }] }), buy('minecraft:map', 9, { functions: [{ function: 'exploration_map', destination: 'nowhere' }] })] },
        { trades: [buy('cool:gone', 1)] },
      ],
    },
  })
  addon.game = new Game()
  const names = namesOf({ 'cool:reed': 'cool:reed' })
  const trades = new Trades(addon, names, new Loot(addon, names))
  trades.overGames()
  const file = path => JSON.parse(trades.files.get(path).contents)
  const paths = () => [...trades.files.keys()]
  // Only the level that differs, and only of the tables that count.
  assert.deepEqual(paths(), ['cool/villager_trade/addon/economy_trades/farmer_trades/2/1_1', 'cool/villager_trade/addon/economy_trades/farmer_trades/2/1_2', 'minecraft/trade_set/farmer/level_2'])
  assert.deepEqual(file('minecraft/trade_set/farmer/level_2'), { amount: 2, trades: ['cool:addon/economy_trades/farmer_trades/2/1_1', 'cool:addon/economy_trades/farmer_trades/2/1_2'] })
  assert.deepEqual(file('cool/villager_trade/addon/economy_trades/farmer_trades/2/1_2'), {
    wants: { id: 'minecraft:emerald', count: { type: 'minecraft:uniform', min: 2, max: 3 } }, gives: { id: 'cool:reed', count: 1 }, max_uses: 2147483647, xp: 4, 'flint:reward_experience': false,
  })

  trades.files.clear()
  trades.own('cool:pedlar', 'pedlar', './trading/pedlar.json', false)
  const [first, second] = ['level_1', 'level_2'].map(level => file(`cool/trade_set/pedlar/${level}`))
  const trade = (level, name) => file(`cool/villager_trade/addon/pedlar/${level}/${name}`)
  assert.equal(paths().some(path => path.includes('level_3')), false, 'what comes with the level before it')
  assert.deepEqual([first.amount, first.trades.length, first['flint:restocks'], first['flint:groups'].map(({ amount }) => amount)], [2, 3, false, [1, 1]])
  assert.deepEqual(trade(1, '1_2'), {
    wants: { id: 'minecraft:emerald', count: 1 }, gives: { id: 'minecraft:stick' }, given_item_modifier: [{ type: 'minecraft:set_count', count: { type: 'minecraft:uniform', min: 1, max: 5 } }], max_uses: 7, xp: 10,
  })
  const book = trade(1, '2_1')
  assert.deepEqual([book.wants.count, book.additional_wants, book.gives.id, book.reputation_discount, book.given_item_modifier[0].type], [4, { id: 'minecraft:book', count: 1 }, 'minecraft:enchanted_book', 0.2, 'minecraft:enchant_randomly'])
  assert.deepEqual(second['flint:groups'].map(({ amount }) => amount), [1, 1], 'the last tier goes with this one')
  const { 'flint:one_of': ways, ...usual } = trade(2, '1_1')
  assert.deepEqual(ways.map(({ gives }) => gives), [{ id: 'cool:reed', count: 1 }, { id: 'minecraft:tipped_arrow', count: 5, components: { 'minecraft:potion_contents': { potion: 'minecraft:long_night_vision' } } }])
  assert.deepEqual([usual, usual.wants], [ways[0], { id: 'minecraft:potion', count: 1, components: { 'minecraft:potion_contents': { potion: 'minecraft:night_vision' } } }])
  assert.equal(trade(2, '2_1').gives.id, 'minecraft:ocean_monument_map')
  assert.deepEqual([...addon.notes], ['trading/pedlar.json: there are no maps that lead to nowhere'])

  // One that sells what the game's farmers do.
  trades.files.clear()
  trades.own('cool:hand', 'hand', 'trading/economy_trades/cleric_trades.json', true)
  assert.deepEqual([paths().length, file('cool/trade_set/hand/level_5')], [5, { amount: 2, trades: '#minecraft:cleric/level_5' }])
  assert.deepEqual(levelsOf({ tiers: [0, 20, 50].map(total_exp_required => ({ total_exp_required, trades: [] })) }).map(({ times }) => times), [0.5, 2, 1])
})

test("changes to one of the game's own mobs", () => {
  const usual = files['behavior_pack/entities/cow.json']['minecraft:entity']
  const cow = (components, groups = usual.component_groups) => ({ ...usual, description: { identifier: 'minecraft:cow' }, components: { ...usual.components, ...components }, component_groups: groups })
  const addon = addonOf({ 'loot_tables/milk.json': { pools: [{ rolls: 1, entries: [{ type: 'item', name: 'minecraft:milk_bucket' }] }] } })
  addon.game = new Game()
  const loot = new Loot(addon, namesOf(), ['loot_tables/milk.json'])
  const mobs = new Mobs(Object.assign(addon, { resources: [], merged: () => ({}) }), namesOf(), new Map(), loot)
  const nothing = { mob: 'minecraft:cow', attributes: [], experience: undefined, fireproof: undefined, burnsInDaylight: undefined }
  assert.deepEqual(mobs.change(cow({})), nothing, 'a copy of the game\'s file')
  assert.equal(loot.files.length + addon.notes.length, 0)
  // Twice as fast on Bedrock is twice as fast on Java, wherever it starts from.
  const changed = mobs.change(cow({ 'minecraft:health': { value: 30, max: 30 }, 'minecraft:attack': { damage: 4 }, 'minecraft:fire_immune': {}, 'minecraft:scale': { value: 1.5 }, 'minecraft:loot': { table: 'loot_tables/milk.json' }, 'minecraft:rideable': {} }, {
    grown: { 'minecraft:movement': { value: 0.5 }, 'minecraft:experience_reward': { on_death: 'query.last_hit_by_player ? 9 : 0' } },
  }))
  assert.deepEqual(changed, { ...nothing, attributes: [['minecraft:max_health', 30], ['minecraft:movement_speed', 0.4], ['minecraft:scale', 1.5]], experience: 9, fireproof: true })
  assert.deepEqual(loot.files.map(({ path }) => path), ['cool/loot_table/addon/milk.json', 'minecraft/loot_table/entities/cow.json'])
  assert.deepEqual([...addon.notes], ['minecraft:cow: what its file changes of rideable is not taken'])
  assert.equal(mobs.change({ description: { identifier: 'minecraft:player' } }), undefined)
})

test("where the game's own mobs turn up", () => {
  const like = files['behavior_pack/spawn_rules/cow.json']['minecraft:spawn_rules'].conditions
  const told = (rules, mob = 'cow') => {
    const addon = addonOf(Object.fromEntries(Object.entries(rules).map(([name, conditions]) => [`spawn_rules/${name}.json`, conditions])))
    addon.game = new Game()
    const mobs = new Mobs(Object.assign(addon, { resources: [], merged: () => ({}) }), namesOf(), new Map())
    return [mobs.changedPlaces(`minecraft:${mob}`), addon.notes, mobs]
  }
  const [, plains, taiga, desert] = ['', 'plains', 'taiga', 'desert'].map(name => `minecraft:${name}`)
  const same = told({ cow: rulesFor('cow', like) })
  assert.deepEqual([same[0], same[1].length], [undefined, 0], "a copy of the game's file")

  // Three times as often on Bedrock is that on Java; what is gone is gone; and what is new comes as the rules have it.
  const [changed, notes] = told({ cow: rulesFor('cow', [{ ...like[0], 'minecraft:weight': { default: 24 } }, like[2], bringing(5, 1, 6, 'desert'), bringing(2, 9, 9, 'desert')]) })
  const at = biome => changed.spawns.filter(({ biomes }) => biomes.includes(biome)).map(({ weight, min, max }) => [weight, min, max])
  assert.equal(changed.mob, 'minecraft:cow')
  assert.deepEqual([at(plains), at(desert), at('minecraft:river'), at('minecraft:mushroom_fields')], [[[30, 4, 4]], [[5, 1, 6]], [], []])
  assert.deepEqual(at(taiga).map(([weight]) => weight), [0])
  assert.equal(notes.length, 0)
  // How many come at once, and what is asked for besides.
  const [more, about] = told({ cow: rulesFor('cow', [{ ...bringing(8, 7, 9, 'plains'), 'minecraft:height_filter': { min: 90, max: 200 } }, like[1], like[2]]) })
  assert.deepEqual(more.spawns.filter(({ biomes }) => biomes.includes(plains)).map(({ weight, min, max }) => [weight, min, max]), [[10, 7, 9]])
  assert.deepEqual([...about], ['minecraft:cow: what its spawn rules change of height_filter is not taken, only where, how often and how many'])
  assert.deepEqual(told({ cow: rulesFor('cow', []) })[0].spawns.map(({ weight }) => weight), [0], 'nowhere')
  // One of the add-on's own comes in place of some of them.
  const [fewer, , mobs] = told({ cow: rulesFor('cow', [{ ...like[0], 'minecraft:permute_type': [{ weight: 75 }, { weight: 25, entity_type: 'cool:bull<cool:big>' }] }, like[1], like[2]]) })
  assert.deepEqual(fewer.spawns.filter(({ biomes }) => biomes.includes(plains)).map(({ weight, min, max }) => [weight, min, max]), [[8, 4, 4]])
  assert.deepEqual(mobs.spawns('cool:bull').map(({ weight, min, max }) => [weight, min, max]), [[2, 2, 3]])
  // Mojang has no rules for it, or none that Java's go by, or it is none that comes by itself.
  assert.deepEqual(told({ goat: rulesFor('goat', [bringing(3, 1, 1, 'desert')]) }, 'goat')[0], { mob: 'minecraft:goat', spawns: [{ biomes: [desert], weight: 3, min: 1, max: 1 }] })
  assert.match(told({ pig: rulesFor('pig', [bringing(3, 1, 1, 'desert')]) }, 'pig')[1][0], /to compare/)
  assert.match(told({ villager: rulesFor('villager_v2', [bringing(3, 1, 1, 'desert')]) }, 'villager_v2')[1][0], /no such mob/)
})

test('structures with the names that things have in Flint', () => {
  const text = value => [value.length, 0, ...Buffer.from(value)]
  const tag = (kind, name, body) => [kind, ...text(name), ...body]
  const int = value => [value, 0, 0, 0]
  const block = (name, states) => [...tag(8, 'name', text(name)), ...tag(10, 'states', [...states, 0]), ...tag(3, 'version', int(1)), 0]
  const file = (lamp, chest, table) => Uint8Array.from([
    10, 0, 0,
    ...tag(9, 'size', [3, ...int(2), ...int(1), ...int(1)]),
    ...tag(9, 'block_palette', [10, ...int(2), ...lamp, ...block('minecraft:stone', [])]),
    ...tag(9, 'Items', [10, ...int(1), ...tag(8, 'Name', text(chest)), ...tag(1, 'Count', [3]), 0]),
    ...tag(8, 'LootTable', text(table)),
    ...tag(11, 'numbers', [...int(1), 1, 2, 3, 4]),
    0,
  ])
  const states = new Map([['cool:lamp', { turnsBy: 'horizontal', offset: 0, shape: 'cube', properties: [{ state: 'cool:lit', property: 'lit', values: [false, true], names: ['false', 'true'] }], traits: ['cardinal_direction'] }]])
  const names = namesOf({ 'cool:lamp': 'cool:lamp', 'other:gem': 'cool:other_gem' })
  const table = path => (path === 'loot_tables/hut.json' ? 'cool:addon/hut' : undefined)
  const theirs = file(block('cool:lamp', [...tag(1, 'cool:lit', [1]), ...tag(8, 'minecraft:cardinal_direction', text('north'))]), 'other:gem', 'loot_tables/hut.json')
  const flints = file([...tag(8, 'name', text('cool:lamp')), ...tag(10, 'states', [...tag(8, 'flint:facing', text('south')), ...tag(8, 'flint:lit', text('true')), 0]), 0], 'cool:other_gem', 'cool:addon/hut')
  assert.deepEqual([...withOwn(theirs, names, states, table)], [...flints])
  // One with nothing of the add-on's own stays as it is, and one that ends too early is told.
  assert.equal(withOwn(theirs, namesOf(), new Map(), () => undefined), theirs)
  assert.throws(() => withOwn(theirs.slice(0, 40), names, states, table), /ends too early/)
  // Jigsaw blocks name pools, and the block that they become.
  const jigsaw = (pool, block) => Uint8Array.from([10, 0, 0, ...tag(8, 'target_pool', text(pool)), ...tag(8, 'final_state', text(block)), 0])
  const pools = id => (id === 'other:yard' ? 'cool:other_yard' : undefined)
  assert.deepEqual([...withOwn(jigsaw('other:yard', 'other:gem["other:cut"=1]'), names, states, table, pools)], [...jigsaw('cool:other_yard', 'cool:other_gem')])
  assert.equal(withOwn(theirs.with(4, theirs[4]), namesOf(), new Map(), () => undefined, pools).length, theirs.length)
})

test('structures of many pieces', () => {
  const file = (kind, id, body) => ({ format_version: '1.21.20', [`minecraft:${kind}`]: { description: { identifier: id }, ...body } })
  const one = (location, more) => ({ element_type: 'minecraft:single_pool_element', location, ...more })
  const addon = addonOf({
    'worldgen/a/camp.json': file('jigsaw', 'Cool:camp', {
      biome_filters: [{ test: 'has_biome_tag', value: 'swamp' }], step: 'surface_structures', terrain_adaptation: 'beard_thin', start_pool: 'cool:tents', max_depth: 30,
      start_height: { type: 'uniform', min: { from_sea: 3 }, max: { below_top: 10 } }, heightmap_projection: 'ocean_floor', max_distance_from_center: { horizontal: 128, vertical: 40 }, dimension_padding: { top: 4 },
      pool_aliases: [{ type: 'random', alias: 'cool:any', targets: [{ data: 'cool:tents', weight: 2 }, { data: 'village/plains/houses' }] }],
    }),
    'worldgen/plain.json': file('jigsaw', 'cool:plain', { biome_filters: [{ test: 'has_biome_tag', value: 'no_such_tag' }], start_pool: 'minecraft:village/plains/houses', start_height: { type: 'constant', value: { above_bottom: 8 } } }),
    'worldgen/lost.json': file('jigsaw', 'cool:lost', { start_pool: 'cool:gone', start_height: { absolute: 1 } }),
    'worldgen/camps.json': file('structure_set', 'cool:camps', { placement: { type: 'minecraft:random_spread', spacing: 4, separation: 9, salt: 5 }, structures: [{ structure: 'cool:camp', weight: 3 }, { structure: 'cool:lost', weight: 1 }] }),
    'worldgen/losts.json': file('structure_set', 'cool:losts', { structures: [{ structure: 'cool:lost', weight: 1 }] }),
    'worldgen/tents.json': file('template_pool', 'cool:tents', {
      fallback: 'other:yard',
      elements: [
        { weight: 500, element: one('cool/tent', { processors: 'cool:old', projection: 'terrain_matching' }) },
        { element: one('trail_ruins/tower/one_room_1', { processors: [{ processor_type: 'block_ignore', blocks: ['stone', 'cool:lamp'] }] }) },
        { element: one('cool/gone') },
        { element: { element_type: 'minecraft:feature_pool_element', feature: 'cool:reeds' } },
        { element: { element_type: 'minecraft:list_pool_element', elements: [one('cool/tent'), one('cool/gone')] } },
        { element: { element_type: 'minecraft:empty_pool_element' } },
      ],
    }),
    'worldgen/yard.json': file('template_pool', 'other:yard', { fallback: 'cool:tents', elements: [] }),
    'worldgen/old.json': file('processor_list', 'cool:old', {
      processors: [
        { processor_type: 'minecraft:rule', rules: [
          { input_predicate: { predicate_type: 'minecraft:random_block_match', block: 'minecraft:gravel', probability: 0.2 }, output_state: { name: 'cool:lamp', states: { 'cool:lit': true } } },
          { input_predicate: { predicate_type: 'minecraft:blockstate_match', block_state: { name: 'dirt', states: { dirt_type: 'coarse' } } }, output_state: 'cool:nothing' },
        ] },
        { processor_type: 'minecraft:capped', limit: 6, delegate: { processor_type: 'minecraft:rule', rules: [
          { input_predicate: { predicate_type: 'minecraft:tag_match', tag: 'minecraft:sand' }, output_state: { name: 'minecraft:suspicious_sand' }, block_entity_modifier: { type: 'minecraft:append_loot', loot_table: 'loot_tables/entities/trail_ruins_brushable_block_common.json' } },
        ] } },
        { processor_type: 'minecraft:odd' },
        { processor_type: 'minecraft:protected_blocks', value: 'minecraft:features_cannot_replace' },
      ],
    }),
    'worldgen/what.json': { 'minecraft:odd': {} },
  })
  const jigsaws = new Jigsaws(addon, namesOf({ 'cool:lamp': 'cool:lamp' }))
  assert.deepEqual([jigsaws.own('template_pool', 'other:yard'), jigsaws.own('structure', 'cool:camp'), jigsaws.own('structure', 'cool:tents')], ['cool:other_yard', 'cool:camp', undefined])
  const states = new Map([['cool:lamp', { turnsBy: 'fixed', offset: 0, shape: 'cube', properties: [{ state: 'cool:lit', property: 'lit', values: [false, true], names: ['false', 'true'] }], traits: [] }]])
  const template = location => {
    if (location.endsWith('gone')) throw new Error(`there is no structures/${location}.mcstructure`)
    return location.startsWith('trail') ? `minecraft:${location}` : `cool:addon/${location}`
  }
  const files = jigsaws.build(template, id => (id === 'cool:reeds' ? id : undefined), states, () => undefined)
  const made = Object.fromEntries(files.map(({ path, contents }) => [path.replace(/^cool\/worldgen\/|\.json$/g, ''), JSON.parse(contents)]))
  assert.deepEqual(Object.keys(made).sort(), ['processor_list/old', 'structure/camp', 'structure/plain', 'structure_set/camps', 'template_pool/other_yard', 'template_pool/tents'])
  const { biomes, size, start_height: height, max_distance_from_center: far, ...camp } = made['structure/camp']
  assert.deepEqual([biomes, size, far, camp.project_start_to_heightmap, camp.dimension_padding], [['minecraft:swamp'], 20, { horizontal: 116, vertical: 40 }, 'OCEAN_FLOOR_WG', { bottom: 0, top: 4 }])
  assert.deepEqual(height, { type: 'minecraft:uniform', min_inclusive: { absolute: 66 }, max_inclusive: { below_top: 10 } })
  assert.deepEqual(camp.pool_aliases, [{ type: 'minecraft:random', alias: 'cool:any', targets: [{ data: 'cool:tents', weight: 2 }, { data: 'minecraft:village/plains/houses', weight: 1 }] }])
  assert.deepEqual([made['structure/plain'].start_height, made['structure/plain'].biomes], [{ above_bottom: 8 }, []])
  assert.deepEqual(made['structure_set/camps'], { structures: [{ structure: 'cool:camp', weight: 3 }], placement: { type: 'minecraft:random_spread', salt: 5, spacing: 4, separation: 3, spread_type: 'linear' } })
  const { elements, fallback } = made['template_pool/tents']
  assert.equal(fallback, 'cool:other_yard')
  assert.equal(made['template_pool/other_yard'].fallback, 'cool:tents')
  assert.deepEqual(elements.map(({ element, weight }) => [element.element_type.slice('minecraft:'.length), weight]), [['single_pool_element', 150], ['single_pool_element', 1], ['feature_pool_element', 1], ['list_pool_element', 1], ['empty_pool_element', 1]])
  assert.deepEqual([elements[0].element.location, elements[0].element.processors, elements[0].element.projection], ['cool:addon/cool/tent', 'cool:old', 'terrain_matching'])
  assert.deepEqual(elements[1].element.processors, { processors: [{ processor_type: 'minecraft:block_ignore', blocks: [{ 'flint:bedrock': 'minecraft:stone', states: {} }, { id: 'cool:lamp', properties: {} }] }] })
  assert.deepEqual([elements[2].element.feature, elements[3].element.elements.length], [{ feature: 'cool:reeds', placement: [] }, 1])
  const [rule, capped, keeps, ...more] = made['processor_list/old'].processors
  const always = { predicate_type: 'minecraft:always_true' }
  assert.deepEqual(rule.rules, [{ input_predicate: { predicate_type: 'minecraft:random_block_match', block: { 'flint:bedrock': 'minecraft:gravel', states: {} }, probability: 0.2 }, location_predicate: always, output_state: { id: 'cool:lamp', properties: { lit: 'true' } } }])
  assert.deepEqual([capped.limit, capped.delegate.rules[0].block_entity_modifier.loot_table, capped.delegate.rules[0].input_predicate.tag], [6, 'minecraft:archaeology/trail_ruins_common', 'minecraft:sand'])
  assert.deepEqual([keeps.value, more.length], ['#minecraft:features_cannot_replace', 0])
  for (const word of [/what\.json is left out/, /lost\.json: there is no pool cool:gone/, /losts\.json: none of its structures/, /camps\.json: the structure cool:lost is left out/, /tents\.json: there is no structures\/cool\/gone/, /old\.json: there is no processor minecraft:odd/, /old\.json: there is no block cool:nothing/, /plain\.json: none of the biomes/]) {
    assert.ok(addon.notes.some(note => word.test(note)), `${word}: ${addon.notes.join('\n')}`)
  }
})

test('biomes of an add-on, with their ground, looks and mobs', () => {
  const biome = (id, components) => ({ 'minecraft:biome': { description: { identifier: id }, components: Object.fromEntries(Object.entries(components).map(([name, of]) => [`minecraft:${name}`, of])) } })
  const takes = (targets, amount = 0.5, more = {}) => ({ replacements: [{ dimension: 'minecraft:overworld', targets, amount, ...more }] })
  const files = {
    'biomes/bog.json': biome('Cool:Bog', {
      climate: { temperature: 0.7, downfall: 0.9, ash: 0.4 },
      tags: { tags: ['animal', 'monster', 'swamp', 'overworld', 'bog', 'spawns_slimes_on_surface'] },
      replace_biomes: takes(['minecraft:swampland', 'river', 'minecraft:no_such'], 0.3, { noise_frequency_scale: 2 }),
      surface_builder: { builder: { type: 'minecraft:swamp', top_material: 'cool:moss', mid_material: { name: 'minecraft:dirt', states: { dirt_type: 'coarse' } }, max_puddle_depth_below_sea_level: 2 } },
      surface_material_adjustments: { adjustments: [{ materials: { top_material: 'minecraft:mud' }, noise_frequency_scale: 0.0625, noise_range: [0.2, 1], height_range: ['variable.sea_level', 'variable.sea_level + 4'] }, { materials: { top_material: 'cool:moss' }, noise_frequency_scale: 0.25, noise_range: [-1, -0.2] }, { noise_frequency_scale: 0.25, noise_range: [0.2, 1] }] },
      village_type: { type: 'taiga' },
    }),
    'biomes/bare.json': biome('cool:bare', { climate: { downfall: 0 }, tags: { tags: ['animal', 'odd'] }, replace_biomes: takes('minecraft:plains', 1) }),
    'biomes/nowhere.json': biome('cool:nowhere', { climate: {} }),
    'biomes/plains.json': biome('minecraft:plains', { climate: { temperature: 2 } }),
    'biomes/odd.json': biome('cool:odd', { replace_biomes: takes('minecraft:plains'), surface_builder: { builder: { type: 'minecraft:overworld', top_material: 'gone:grass' } } }),
    'biomes/bog.client_biome.json': { 'minecraft:client_biome': { description: { identifier: 'cool:bog' }, components: {
      'minecraft:sky_color': { sky_color: '#FF8800' }, 'minecraft:fog_appearance': { fog_identifier: 'cool:mist' }, 'minecraft:water_appearance': { surface_color: [16, 32, 255], surface_opacity: 0.5 },
      'minecraft:grass_appearance': { color: { color_map: 'swamp_grass' } }, 'minecraft:ambient_sounds': { loop: 'cool.hum' }, 'minecraft:biome_music': { music_definition: 'bog' },
    } } },
    'fogs/mist.json': { 'minecraft:fog_settings': { description: { identifier: 'cool:mist' }, distance: { air: { fog_start: 0.5, fog_end: 1, fog_color: '#112233', render_distance_type: 'render' }, water: { fog_start: 0, fog_end: 12, fog_color: '#445566', render_distance_type: 'fixed' } } } },
    'sounds/music_definitions.json': { bog: { event_name: 'cool.tune', min_delay: 10, max_delay: 20 } },
  }
  const addon = Object.assign(addonOf(files), { merged: (path, inside = file => file) => inside(files[path] ?? {}) })
  // (Both packs lie in one list here.)
  addon.all = (_, folder) => Object.keys(files).filter(path => path.startsWith(`${folder}/`)).map(path => [path, files[path]])
  const heard = { id: name => (name.startsWith('cool.') ? `cool:${name.slice(5)}` : undefined) }
  const made = ownBiomes(addon, namesOf({ 'cool:moss': 'cool:moss' }), new Map(), heard)
  const file = name => JSON.parse(made.files.find(({ path }) => path === `cool/worldgen/${name}.json`).contents)

  const bog = file('biome/bog')
  assert.equal(bog['flint:like'], 'minecraft:swamp')
  assert.deepEqual(bog['flint:land'].takes, [{ dimension: 'minecraft:overworld', from: ['minecraft:swamp', 'minecraft:river'], share: 0.257, size: 250 }])
  assert.deepEqual([bog.temperature, bog.downfall, bog.has_precipitation], [0.7, 0.9, true])
  assert.deepEqual(bog.effects, { water_color: '#1020ff', grass_color_modifier: 'swamp' })
  assert.deepEqual(bog.attributes, {
    'minecraft:visual/sky_color': '#ff8800', 'minecraft:visual/fog_color': '#112233', 'minecraft:visual/water_fog_color': '#445566', 'minecraft:visual/water_fog_end_distance': 12,
    'minecraft:visual/ambient_particles': [{ particle: { type: 'minecraft:ash' }, probability: 0.05 }],
    'minecraft:audio/ambient_sounds': { loop: 'cool:hum' }, 'minecraft:audio/background_music': { default: { sound: 'cool:tune', min_delay: 200, max_delay: 400 } },
  })
  assert.deepEqual(bog['flint:bedrock'], { 'minecraft:water_appearance': { surface_opacity: 0.5 }, 'minecraft:grass_appearance': { color: { color_map: 'swamp_grass' } } })
  // The ground: puddles first, then where the mud is, then what is everywhere.
  const [{ if_true: high, then_run: ground }] = [bog['flint:land'].ground]
  assert.equal(high.type, 'minecraft:above_preliminary_surface')
  const [puddles, dry, moss, mud] = ground.sequence
  assert.equal(puddles.then_run.if_true.anchor.absolute, 61)
  assert.deepEqual([mud.if_true.noise, mud.if_true.min_threshold, mud.if_true.max_threshold], ['minecraft:surface', 0.2, 1])
  assert.deepEqual([dry, moss].map(({ if_true: at }) => [at.noise, at.min_threshold, at.max_threshold]), [['cool:ground/bog_spread2', 0.2, 1], ['cool:ground/bog_spread2', -1, -0.2]])
  assert.deepEqual([mud.then_run.if_true.anchor.absolute, mud.then_run.then_run.if_true.invert.anchor.absolute], [63, 68])
  assert.deepEqual(file('noise/ground/bog_spread2'), { base_amplitude: 0.94, base_octave: -4, octave_count: 3 })
  assert.equal(made.files.length, 3)
  const blocks = JSON.stringify(ground).match(/"result_state":\{"name":"[^"]*"/g).map(one => one.split('"')[5])
  assert.deepEqual([...new Set(blocks)].sort(), ['cool:moss', 'minecraft:dirt', 'minecraft:gravel', 'minecraft:mud', 'minecraft:water'])

  // Tags that no biome of the game has: only what all land has, no monsters, and the animals of a farm.
  const bare = file('biome/bare')
  assert.deepEqual(bare['flint:like'].biome, 'minecraft:stony_peaks')
  const { spawns_by_category: lives } = bare.attributes['minecraft:gameplay/natural_mob_spawns'].argument
  assert.deepEqual([bare.has_precipitation, lives.monster, lives.creature.length], [false, [], 4])

  assert.deepEqual([...made.ids], [['cool:bog', 'cool:bog'], ['cool:bare', 'cool:bare']])
  const tagged = name => made.tags.find(({ tag }) => tag === `minecraft:${name}`)?.members
  assert.deepEqual([tagged('is_overworld'), tagged('has_structure/village_taiga'), tagged('allows_surface_slime_spawns')], [['cool:bog', 'cool:bare'], ['cool:bog'], ['cool:bog']])
  // They are among all others from here on.
  assert.deepEqual(biomesOf({ test: 'has_biome_tag', value: 'bog' }), ['cool:bog'])
  assert.ok(biomesOf({ test: 'has_biome_tag', value: 'swamp' }).includes('cool:bog'))
  assert.deepEqual(biomesOf({ test: 'is_biome', value: 'cool:bog' }), ['cool:bog'])
  assert.deepEqual(addon.notes, [
    'biomes/nowhere.json: it is nowhere: it takes no land from any biome that there is (minecraft:replace_biomes)',
    'biomes/odd.json: there is no block gone:grass',
  ])
})

/** What a resource pack with these files (JSON, or a text) changes of the game's own: its files for the packs by their paths, and what Java was asked for. */
function looksOf(pack, own = []) {
  const all = { 'manifest.json': { header: {}, modules: [{ type: 'resources' }] }, ...pack }
  globalThis.packed = Object.fromEntries(Object.entries(all).map(([path, file]) => [`marsh/${path}`, typeof file === 'string' ? file : JSON.stringify(file)]))
  globalThis.swaps = []
  const addon = new Addon(Object.keys(globalThis.packed))
  const looks = new GameLooks(addon).read(name => own.includes(name))
  const files = edition => Object.fromEntries([...looks.files.values()].filter(file => file.edition === edition).map(({ path, contents }) => [path, contents && new TextDecoder().decode(contents)]))
  return { bedrock: files('bedrock'), java: files('java'), swaps: globalThis.swaps, notes: [...addon.notes], found: looks.found }
}
const png = 'a picture'

test("what packs change of the game's own biomes", () => {
  const client = (id, components) => ({ 'minecraft:client_biome': { description: { identifier: `minecraft:${id}` }, components: Object.fromEntries(Object.entries(components).map(([name, about]) => [`minecraft:${name}`, about])) } })
  const fog = (id, distance) => ({ 'minecraft:fog_settings': { description: { identifier: `minecraft:fog_${id}` }, distance } })
  const air = (fog_color, fog_end = 1) => ({ air: { fog_start: 0.92, fog_end, fog_color, render_distance_type: fog_end > 1 ? 'fixed' : 'render' } })
  const made = files => {
    const all = { 'manifest.json': { header: {}, modules: [{ type: 'resources' }, { type: 'data' }] }, ...files }
    globalThis.packed = Object.fromEntries(Object.entries(all).map(([path, file]) => [`marsh/${path}`, JSON.stringify(file)]))
    const addon = new Addon(Object.keys(globalThis.packed))
    const [found, notes] = [gameBiomes(addon, { id: name => (name.startsWith('music.') ? `minecraft:${name}` : undefined) }), [...addon.notes]]
    return { notes, ...Object.fromEntries(found.map(({ path, contents }) => [path.replace('minecraft/worldgen/biome/', ''), JSON.parse(contents)])) }
  }
  // Nothing about biomes: nothing of the game's is asked for. And what is a copy of the game's changes nothing.
  assert.deepEqual(made({}), { notes: [] })
  assert.deepEqual(made({
    'biomes_client.json': { biomes: { default: { water_surface_color: '#000000' }, plains: { water_surface_color: '#44AFF5', fog_identifier: 'minecraft:fog_plains' } } },
    'biomes/forest.client_biome.json': client('forest', { water_appearance: { surface_color: '#1E97F2' }, fog_appearance: { fog_identifier: 'minecraft:fog_forest' }, biome_music: { music_definition: 'forest' } }),
    'fogs/the_end_fog_setting.json': fog('the_end', { air: { fog_start: 0.92, fog_end: 1, fog_color: '#0B080C', render_distance_type: 'render' } }),
  }), { notes: [] })

  // The list of older packs, and a fog that several have.
  const { notes, ...older } = made({
    'biomes_client.json': { biomes: { plains: { water_surface_color: '#102030', fog_identifier: 'minecraft:fog_plains' } } },
    'fogs/plains_fog_setting.json': fog('plains', { ...air('#ABCDEF', 80), water: { fog_end: 60, fog_color: '#44AFF5', render_distance_type: 'fixed' } }),
  })
  assert.deepEqual(notes, [])
  const mist = { 'minecraft:visual/fog_color': '#abcdef', 'minecraft:visual/fog_start_distance': 0.92, 'minecraft:visual/fog_end_distance': 80 }
  assert.deepEqual(older['plains.json'], { 'flint:like': 'minecraft:plains', 'flint:bedrock': {}, effects: { water_color: '#102030' }, attributes: mist })

  // Files of their own; the climate; and one of Bedrock's that is several of Java's.
  const newer = made({
    'biomes/forest.client_biome.json': client('forest', { sky_color: { sky_color: '#ff8800' }, grass_appearance: { color: '#112233' } }),
    'fogs/end.json': fog('the_end', air('#445566')),
    'forest.biome.json': {},
    'biomes/forest.biome.json': { 'minecraft:biome': { description: { identifier: 'minecraft:forest' }, components: { 'minecraft:climate': { temperature: 0.1, downfall: 0.8 }, 'minecraft:village_type': { type: 'desert' }, 'minecraft:tags': { tags: ['forest', 'odd'] } } } },
  })
  assert.deepEqual(newer['forest.json'], { 'flint:like': 'minecraft:forest', 'flint:bedrock': {}, temperature: 0.1, effects: { grass_color: '#112233' }, attributes: { 'minecraft:visual/sky_color': '#ff8800' } })
  assert.deepEqual(Object.keys(newer).filter(name => name.includes('end')).sort(), ['end_barrens.json', 'end_highlands.json', 'end_midlands.json', 'small_end_islands.json', 'the_end.json'])
  assert.deepEqual(newer['end_barrens.json'], { 'flint:like': 'minecraft:end_barrens', 'flint:bedrock': {}, attributes: { 'minecraft:visual/fog_color': '#445566' } })
  assert.match(newer.notes.join(), /^forest keeps the ground .*\(not minecraft:village_type\)$/)
})

test("pictures in place of the game's own", () => {
  const { bedrock, swaps, java, found } = looksOf({
    'textures/blocks/planks_oak.png': png, 'textures/ui/White.png': png, 'textures/ui/White.json': { nineslice_size: 1 }, 'textures/blocks/own_thing.png': png,
    'textures/blocks/planks_oak.texture_set.json': { 'minecraft:texture_set': { color: 'planks_oak', metalness_emissive_roughness: 'planks_mer', normal: '#ff0000' } }, 'textures/blocks/planks_mer.png': png,
  })
  assert.deepEqual(Object.keys(bedrock).sort(), ['textures/blocks/planks_mer.png', 'textures/blocks/planks_oak.png', 'textures/blocks/planks_oak.texture_set.json', 'textures/ui/White.json', 'textures/ui/White.png'])
  // (One that nothing says how it moves stands still.)
  assert.deepEqual(swaps, [['blocks/planks_oak', 'marsh/textures/blocks/planks_oak.png', 1, false, [0]], ['ui/White', 'marsh/textures/ui/White.png', 1, false, [0]]])
  assert.deepEqual(Object.keys(java), ['minecraft/blocks/planks_oak.png'])
  assert.match(found[0], /^5 files .*\(1 picture on Java too/)
})

test("lists that give the game's own things other pictures", () => {
  const { bedrock, swaps, notes } = looksOf({
    'textures/terrain_texture.json': {
      texture_data: {
        // The game's own word on one, another picture, another for the second kind, and one of the add-on's.
        plain: { textures: 'textures/blocks/plain' }, lamp: { textures: 'textures/cool/lamp' }, wood: { textures: ['textures/blocks/oak', { variations: [{ path: 'textures/cool/birch' }, { path: 'textures/cool/birch2' }] }] },
        cool_side: { textures: 'textures/cool/side' }, cool_top: { textures: 'textures/cool/top' }, 'cool:brick': { textures: 'textures/cool/brick' },
      },
    },
    'textures/item_texture.json': { texture_data: { bread: { textures: 'textures/cool/loaf' }, 'cool:sword': { textures: 'textures/cool/sword' } } },
    'textures/flipbook_textures.json': [{ flipbook_texture: 'textures/cool/birch', atlas_tile: 'wood', atlas_index: 1, ticks_per_frame: 5, frames: [0, 2], blend_frames: false }, { flipbook_texture: 'textures/cool/brick', atlas_tile: 'cool:brick' }],
    'blocks.json': { bale: { textures: { up: 'cool_top', down: 'plain', side: 'cool_side' }, sound: 'grass' }, slab: { textures: 'plain' }, 'cool:brick': { textures: 'cool:brick' } },
    ...Object.fromEntries(['lamp', 'birch', 'birch2', 'side', 'top', 'brick', 'loaf', 'sword'].map(name => [`textures/cool/${name}.png`, png])),
  })
  assert.deepEqual(Object.keys(JSON.parse(bedrock['textures/terrain_texture.json']).texture_data).sort(), ['cool_side', 'cool_top', 'lamp', 'wood'])
  assert.deepEqual(Object.keys(JSON.parse(bedrock['blocks.json'])).sort(), ['bale', 'format_version'])
  assert.deepEqual(Object.keys(JSON.parse(bedrock['textures/item_texture.json']).texture_data), ['bread'])
  assert.equal(JSON.parse(bedrock['textures/flipbook_textures.json']).length, 1)
  assert.deepEqual(Object.keys(bedrock).filter(path => path.endsWith('.png')).map(path => path.slice(14, -4)).sort(), ['birch', 'birch2', 'lamp', 'loaf', 'side', 'top'])
  assert.deepEqual(swaps.map(([name, path, ...how]) => [name, path.replace('marsh/textures/cool/', ''), ...how]), [
    ['blocks/lamp', 'lamp.png', 3, true, []],
    ['blocks/birch', 'birch.png', 5, false, [0, 2]],
    ['blocks/bale_side', 'side.png', 1, false, [0]],
    ['items/bread', 'loaf.png', 1, false, [0]],
  ])
  // (What is on top of it is on others too.)
  assert.deepEqual(notes, ["Java players see bale as it was: others of the game's blocks have its pictures too"])
})

test("mobs of the game's that look otherwise", () => {
  const pig = (more, id = 'minecraft:pig') => ({ 'minecraft:client_entity': { description: { identifier: id, textures: { default: 'textures/entity/pig/pig_v3' }, geometry: { default: 'geometry.pig' }, ...more } } })
  const shape = name => ({ 'minecraft:geometry': [{ description: { identifier: name } }] })
  // The same as the game's: nothing to change.
  assert.deepEqual(looksOf({ 'entity/pig.entity.json': pig({}) }).bedrock, {})
  const other = looksOf({ 'entity/Pig.entity.json': pig({ textures: { default: 'textures/cool/boar' } }), 'textures/cool/boar.png': png })
  assert.deepEqual(Object.keys(other.bedrock), ['entity/pig.entity.json', 'textures/cool/boar.png'])
  assert.deepEqual(other.swaps[0].slice(0, 2), ['entity/pig/pig_v3', 'marsh/textures/cool/boar.png'])
  // Another shape, with all it needs. Java stays as it is.
  const shaped = looksOf({
    'entity/pig.entity.json': pig({ geometry: { default: 'geometry.boar' }, animations: { walk: 'animation.boar.walk', move: 'controller.animation.boar' }, textures: { default: 'textures/cool/boar' } }),
    'models/entity/boar.geo.json': shape('geometry.boar'), 'animations/boar.json': { animations: { 'animation.boar.walk': {} } }, 'textures/cool/boar.png': png,
    'animation_controllers/boar.json': { animation_controllers: { 'controller.animation.boar': { states: { default: { particle_effects: [{ effect: 'cool:puff' }] } } } } },
    'particles/puff.json': { particle_effect: { description: { identifier: 'cool:puff', basic_render_parameters: { texture: 'textures/particle/puff' } } } }, 'textures/particle/puff.png': png,
    // These are the add-on's own thing's, and another one for the game's.
    'entity/hog.entity.json': pig({ geometry: { default: 'geometry.hog' } }, 'cool:hog'), 'models/entity/hog.geo.json': shape('geometry.hog'), 'models/entity/cow.geo.json': { 'geometry.cow.v1.8': {} },
    'particles/own.json': { particle_effect: { description: { identifier: 'cool:own' } } },
  }, ['geometry.hog'])
  assert.deepEqual(Object.keys(shaped.bedrock).sort(), [
    'animation_controllers/boar.json', 'animations/boar.json', 'entity/pig.entity.json', 'models/entity/boar.geo.json', 'models/entity/cow.geo.json', 'particles/puff.json', 'textures/cool/boar.png', 'textures/particle/puff.png',
  ])
  assert.deepEqual([shaped.swaps.length, shaped.notes], [1, ["Java players see pig in the game's own shape, with the game's own picture"]])
})

test("texts, letters and pages in place of the game's own", () => {
  const { bedrock, java, notes } = looksOf({
    'texts/en_US.lang': 'pack.name=Cool\nitem.apple.name=Orchard Apple\t# a note\n## more\nitem.cool:sword.name=Sword\nentity.pig.name=Boar\ngui.done=Ready\ntile.planks.oak.name=Boards\ntile.stone.name=Rock\nui.left=Still %1$d\n',
    'font/glyph_E1.png': png, 'ui/hud_screen.json': { image: { texture: 'textures/cool/bar' } }, 'textures/cool/bar.png': png,
    'ui/_ui_defs.json': { ui_defs: ['ui/a.json'] }, 'fogs/plains.json': {}, 'biomes_client.json': { biomes: { plains: { water_surface_color: '#ff0000' }, 'cool:land': {} } }, 'somewhere/else.json': {},
    'subpacks/large/textures/blocks/stone.png': png, 'ui/two words.json': {},
  })
  assert.equal(bedrock['texts/en_US.lang'], 'item.apple.name=Orchard Apple\nentity.pig.name=Boar\ngui.done=Ready\ntile.planks.oak.name=Boards\ntile.stone.name=Rock\nui.left=Still %1$d\n')
  assert.deepEqual(JSON.parse(java['minecraft/lang/en_us.json']), {
    'item.minecraft.apple': 'Orchard Apple', 'entity.minecraft.pig': 'Boar', 'gui.done': 'Ready', 'block.minecraft.oak_planks': 'Boards', 'block.minecraft.stone': 'Rock', 'item.minecraft.stone': 'Rock',
    left: 'Still %1$s',
  })
  assert.deepEqual(JSON.parse(bedrock['biomes_client.json']), { biomes: { plains: { water_surface_color: '#ff0000' } } })
  assert.deepEqual(Object.keys(bedrock).sort(), ['biomes_client.json', 'fogs/plains.json', 'font/glyph_E1.png', 'texts/en_US.lang', 'textures/cool/bar.png', 'ui/_ui_defs.json', 'ui/hud_screen.json'])
  assert.deepEqual(globalThis.swaps.map(([name]) => name), ['font/glyph_e1'])
  assert.equal(notes.length, 2)
  assert.deepEqual([pathsOf('a'), pathsOf([{ path: 'b' }, 'c']), onSide({ up: 'a', side: 'b' }, 'north'), onSide({ side: 'b' }, 'up')], [['a'], ['b', 'c'], 'b', undefined])
  assert.deepEqual(madeIn({ 'geometry.a:geometry.b': {}, format_version: '1.8.0' }), ['geometry.a'])
})

test("sounds in place of the game's own", () => {
  const { bedrock, java, found } = looksOf({
    // One of two by the name of the game's file, one that is another in the list, and one that the game plays in another's place.
    'sounds/mob/pig/say1.ogg': png, 'sounds/random/pop.fsb': png, 'sounds/cool/Step.ogg': png, 'sounds/cool/moo.ogg': png, 'sounds/cool/other.ogg': png,
    'sounds/sound_definitions.json': {
      sound_definitions: { 'mob.pig.step': { sounds: [{ name: 'sounds/cool/Step', volume: 0.5, pitch: 1, weight: 2 }] }, 'cool.moo': { sounds: ['sounds/cool/moo'] }, 'cool.other': { sounds: ['sounds/cool/other'] } },
    },
    'sounds.json': { entity_sounds: { entities: { cow: { events: { ambient: 'cool.moo', hurt: { sound: 'mob.cow.say' } } }, 'cool:hog': { events: { ambient: 'cool.other' } } } } },
  })
  assert.deepEqual(Object.keys(bedrock).sort(), ['sounds.json', 'sounds/cool/Step.ogg', 'sounds/cool/moo.ogg', 'sounds/mob/pig/say1.ogg', 'sounds/random/pop.fsb', 'sounds/sound_definitions.json'])
  assert.deepEqual(Object.keys(JSON.parse(bedrock['sounds/sound_definitions.json']).sound_definitions).sort(), ['cool.moo', 'mob.pig.step'])
  assert.deepEqual(JSON.parse(java['minecraft/sounds.json']), {
    'entity.pig.ambient': { sounds: [{ name: 'minecraft:marsh/mob/pig/say1' }] },
    'entity.pig.step': { replace: true, sounds: [{ name: 'minecraft:marsh/cool/step', volume: 0.5, pitch: 1, weight: 2 }] },
    'entity.cow.ambient': { replace: true, sounds: [{ name: 'minecraft:marsh/cool/moo' }] },
  })
  assert.deepEqual(Object.keys(java).sort(), ['minecraft/sounds.json', 'minecraft/sounds/marsh/cool/moo.ogg', 'minecraft/sounds/marsh/cool/step.ogg', 'minecraft/sounds/marsh/mob/pig/say1.ogg'])
  assert.match(found[0], /0 pictures and 3 sounds on Java too/)
})

test('shapes as they were written before 1.12', () => {
  const box = name => ({ name, cubes: [{ origin: [0, 0, 0], size: [1, 1, 1], uv: [0, 0] }] })
  const all = shapesOf([{ 'geometry.a': { bones: [box('head')] }, 'geometry.b:geometry.a': { bones: [box('hat')] }, 'geometry.c': { texturewidth: 32, textureheight: 16, bones: [] }, 'geometry.d:geometry.c': { bones: [] } }])
  const size = name => [all.get(name).description.texture_width, all.get(name).description.texture_height]
  // (How high a picture is goes by the picture, where nobody says it.)
  assert.deepEqual(['geometry.a', 'geometry.b', 'geometry.c', 'geometry.d'].map(size), [[64, undefined], [64, undefined], [32, 16], [32, 16]])
  assert.deepEqual(all.get('geometry.b').bones.map(({ name }) => name), ['head', 'hat'])
})
