// Bedrock plugin check: a Bedrock player on a server running the showcase plugin
// (plugin-sdk/examples/showcase) gets what the plugin does, with nothing installed on the
// client: welcome message and title, plugin commands in the command list (with their
// descriptions), replies, the chat filter, protected gold blocks, no TNT, timers, /plugins.
// The server runs in creative mode on a flat world without Java's look (`[looks]` style = "off",
// so that the plugins' pack is the only one), reading console commands from a file:
//   node bplugin.js <port> <console file> [parts]      (appends "op BedPlug" to it partway through)
// With the warden plugin (plugin-sdk/examples/warden) loaded as well, it also checks the
// world side of the API on Bedrock: refused logins, homes kept in the plugin's store,
// sounds, mobs, rich items, effects, containers, particles, sneaking, dropped items,
// messages between plugins, and a sign and a book written on Bedrock reaching the plugin.
// With the gems plugin (plugin-sdk/examples/gems) too, it checks items of a plugin's own:
// the pack Flint builds comes over the game connection piece by piece, the items are in
// the item list and the creative inventory, and arrive under their own ids. Its blocks
// (ruby ore, block of ruby) are real Bedrock blocks: they are in the block list of
// StartGame with their look and hardness, their textures are in the pack, they are placed
// with their items and dug in survival at their own speed. Its smithing and brewing
// recipes are in the crafting data, and its loot changes reach a /loot roll. A block that
// turns (the gem cutter) has a property and turns of its own, and faces its placer; on
// redstone it cuts a ruby, and its own signal lights a lamp.
// With the menus plugin (plugin-sdk/examples/menus) too, it checks what a plugin puts on
// the screen: forms (a menu of buttons, a yes-or-no question, fields to fill in) arrive
// as Bedrock forms and their answers reach the plugin, one form at a time; a boss bar
// and a sidebar show, change and go away. Its item menu opens as a chest that only this
// player is shown (above the head, with the menu's title), once the client has answered
// the latency probe sent with it or after a second without an answer, and again when the
// game refuses it because the chat is still up (forms too); a request to take
// an item is refused and told to the plugin as a click; closing the menu shows the
// world's own block again.
// With the bank plugin (plugin-sdk/examples/bank) too, it checks that a plugin's database
// works for a Bedrock player the same as for a Java one (accounts, refused payments, the
// richest list).
// With the atlas plugin (plugin-sdk/examples/atlas) too, it checks that a map a plugin
// draws reaches a Bedrock player: an item in the hand with the colours of the land.
// With the staff plugin (plugin-sdk/examples/staff) too, it checks what a plugin does to
// one player: flying in survival at another speed, workstations and an ender chest that
// open with no block in the world, a trash chest, a time and weather of their own, and a
// second Bedrock player who vanishes, is given back, and whose inventory can be changed.
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const zlib = require('zlib')
const crypto = require('crypto')
const port = +process.argv[2]
const consoleFile = process.argv[3]
// The parts to run, by the names of their plugins (all of those that are there without any).
const only = process.argv.slice(4)
const results = []
// Player list packets that hold a skin, as they came.
const skins = []

function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

let tick = 0n
function input(c, pos, extra) {
  c.queue('player_auth_input', Object.assign({
    pitch: 90, yaw: 0, position: { x: pos.x, y: pos.y, z: pos.z }, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 90, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: -1, z: 0 }, raw_move_vector: { x: 0, z: 0 },
  }, extra || {}))
}

// A pack's id as the game reads it from ResourcePacksInfo. On the wire a UUID is two
// little-endian halves (as gophertunnel and PocketMine read it); bedrock-protocol hands
// the bytes over in wire order, so each half is turned around here.
function packId(u) {
  const h = u.replace(/-/g, ''), turn = s => s.match(/../g).reverse().join('')
  const x = turn(h.slice(0, 16)) + turn(h.slice(16))
  return `${x.slice(0, 8)}-${x.slice(8, 12)}-${x.slice(12, 16)}-${x.slice(16, 20)}-${x.slice(20)}`
}

// The files of a zip (stored or deflated), enough to look inside the pack.
function unzip(buf) {
  const files = {}
  let end = buf.length - 22
  while (end >= 0 && buf.readUInt32LE(end) !== 0x06054b50) end--
  if (end < 0) return files
  let at = buf.readUInt32LE(end + 16)
  for (let i = buf.readUInt16LE(end + 10); i > 0; i--) {
    const method = buf.readUInt16LE(at + 10), size = buf.readUInt32LE(at + 20), local = buf.readUInt32LE(at + 42)
    const name = buf.toString('utf8', at + 46, at + 46 + buf.readUInt16LE(at + 28))
    const data = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28)
    const raw = buf.subarray(data, data + size)
    files[name] = method === 8 ? zlib.inflateRawSync(raw) : raw
    at += 46 + buf.readUInt16LE(at + 28) + buf.readUInt16LE(at + 30) + buf.readUInt16LE(at + 32)
  }
  return files
}

// The pixels of a picture of 8 bits a channel with transparency: `(x, y)` gives [r, g, b, a].
function pngPixels(buf) {
  if (!buf) return null
  const w = buf.readUInt32BE(16), h = buf.readUInt32BE(20), data = []
  if (buf[24] !== 8 || buf[25] !== 6) return null
  for (let at = 8; at < buf.length; at += 12 + buf.readUInt32BE(at)) {
    if (buf.toString('latin1', at + 4, at + 8) === 'IDAT') data.push(buf.subarray(at + 8, at + 8 + buf.readUInt32BE(at)))
  }
  const raw = zlib.inflateSync(Buffer.concat(data)), out = Buffer.alloc(w * h * 4), row = w * 4
  const paeth = (a, b, c) => { const p = a + b - c, [x, y, z] = [a, b, c].map(v => Math.abs(p - v)); return x <= y && x <= z ? a : y <= z ? b : c }
  for (let y = 0; y < h; y++) {
    const kind = raw[y * (row + 1)]
    for (let i = 0; i < row; i++) {
      const a = i < 4 ? 0 : out[y * row + i - 4], b = y ? out[(y - 1) * row + i] : 0, c = i < 4 || !y ? 0 : out[(y - 1) * row + i - 4]
      out[y * row + i] = raw[y * (row + 1) + 1 + i] + [0, a, b, (a + b) >> 1, paeth(a, b, c)][kind]
    }
  }
  return (x, y) => [...out.subarray(y * row + x * 4, y * row + x * 4 + 4)]
}

// The gems plugin's items, as a Bedrock player gets them: real items of their own, with
// the pack that draws them sent over the game connection.
// The network id of a block without states: FNV-1a over its little-endian NBT
// {name: <id>, states: {}}, as the game works it out for every block.
function blockHash(name) {
  const n = Buffer.from(name)
  const b = Buffer.concat([Buffer.from([10, 0, 0, 8, 4, 0]), Buffer.from('name'), Buffer.from([n.length & 255, n.length >> 8]), n, Buffer.from([10, 6, 0]), Buffer.from('states'), Buffer.from([0, 0])])
  let h = 0x811c9dc5
  for (const x of b) h = Math.imul(h ^ x, 0x01000193) >>> 0
  return h
}

// The same for a state with one property whose value is text.
function blockHashState(name, k, v) {
  return blockHashStates(name, { [k]: v })
}

// The same with several, which count in the order of their names.
function blockHashStates(name, states) {
  const s = x => { const b = Buffer.from(x); return Buffer.concat([Buffer.from([b.length & 255, b.length >> 8]), b]) }
  const parts = [Buffer.from([10, 0, 0, 8]), s('name'), s(name), Buffer.from([10]), s('states'), ...Object.keys(states).sort().flatMap(k => [Buffer.from([8]), s(k), s(states[k])]), Buffer.from([0, 0])]
  let h = 0x811c9dc5
  for (const x of Buffer.concat(parts)) h = Math.imul(h ^ x, 0x01000193) >>> 0
  return h
}

async function gems(c, run, pack, eye, start) {
  const tips = () => (c.got.text || []).filter(t => t.type === 'tip' || t.type === 'jukebox_popup' || t.type === 'popup').map(t => t.message)
  const listed = ((pack.info && pack.info.texture_packs) || [])[0]
  check('the server lists its pack while a Bedrock player joins', listed && /^[0-9a-f-]{36}$/.test(listed.uuid) && listed.version === '1.0.0' && pack.info.must_accept === false && listed.cdn_url === '', short(pack.info))
  if (!listed) return
  const id = packId(listed.uuid)
  const { data: d, chunks } = pack.all[0] || { data: {}, chunks: [] }
  const zip = Buffer.concat(chunks.map(p => Buffer.from(p.payload)))
  const sum = crypto.createHash('sha256').update(zip).digest('hex')
  check('the pack arrives whole over the game connection', Number(d.size) === zip.length && Number(listed.size) === zip.length && Buffer.from(d.hash || []).toString('hex') === sum &&
    d.pack_type === 'resources' && d.pack_id === `${id}_${listed.version}` && chunks.length === d.chunk_count && chunks.every((p, i) => p.chunk_index === i),
    short(Object.assign({}, d, { hash: Buffer.from(d.hash || []).toString('hex') })) + ' got ' + zip.length + ' bytes in ' + chunks.length + ' piece(s), sha256 ' + sum)
  let files = {}, manifest = {}, atlas = {}
  try { files = unzip(zip); manifest = JSON.parse(files['manifest.json']); atlas = JSON.parse(files['textures/item_texture.json']) } catch (e) { console.log('ERR pack', e.message) }
  check('the pack is the one the server listed', manifest.format_version === 2 && manifest.header && manifest.header.uuid === id && manifest.header.version.join('.') === listed.version &&
    manifest.modules.length === 1 && manifest.modules[0].type === 'resources', short(manifest))
  const png = n => files[n] && files[n].subarray(0, 8).toString('hex') === '89504e470d0a1a0a'
  const lang = String(files['texts/en_US.lang'] || '')
  check('each item has its picture and name in the pack', atlas.texture_name === 'atlas.items' && atlas.texture_data && ['ruby', 'wand'].every(n => atlas.texture_data[`flint_gems_${n}`] &&
    atlas.texture_data[`flint_gems_${n}`].textures === `textures/items/gems/${n}` && png(`textures/items/gems/${n}.png`)) && lang.includes('item.gems:ruby.name=Ruby') && lang.includes('item.gems:wand.name=Magic Wand'),
    short(Object.keys(files)) + ' ' + short(atlas) + ' ' + short(lang))
  let terrain = {}, sounds = {}
  try { terrain = JSON.parse(files['textures/terrain_texture.json']); sounds = JSON.parse(files['blocks.json']) } catch (e) { console.log('ERR pack blocks', e.message) }
  const tex = terrain.texture_data || {}
  check('each block has its textures, sound and name in the pack', terrain.texture_name === 'atlas.terrain' &&
    ['ruby_ore', 'ruby_block', 'ruby_block_top'].every(n => tex[`flint_gems_${n}`] && tex[`flint_gems_${n}`].textures === `textures/blocks/gems/${n}` && png(`textures/blocks/gems/${n}.png`)) &&
    sounds['gems:ruby_ore'] && sounds['gems:ruby_ore'].sound === 'stone' && sounds['gems:ruby_block'] && sounds['gems:ruby_block'].sound === 'metal' &&
    lang.includes('tile.gems:ruby_ore.name=Ruby Ore') && lang.includes('tile.gems:ruby_block.name=Block of Ruby'), short(terrain) + ' ' + short(sounds) + ' ' + short(lang))
  // A sound of the plugin's own: in the pack under the name it is played by.
  let heard = {}
  try { heard = JSON.parse(files['sounds/sound_definitions.json']).sound_definitions['gems.chime'] } catch (e) { console.log('ERR pack sounds', e.message) }
  const take = heard.sounds && files[heard.sounds[0].name + '.ogg']
  c.got.play_sound = []; c.got.stop_sound = []
  await run('/gems chime')
  const rang = (c.got.play_sound || []).find(p => p.name === 'gems.chime')
  await run('/gems hush')
  check("a plugin's own sound is in the pack, is played and is stopped", take && take.subarray(0, 4).toString() === 'OggS' && heard.max_distance === 24 && heard.category === 'player' &&
    rang && rang.volume === 1.5 && (c.got.stop_sound || []).some(p => p.name === 'gems.chime'), short(heard) + ' ' + short(c.got.play_sound) + ' ' + short(c.got.stop_sound))
  const stacked = (pack.stack && pack.stack.resource_packs) || []
  check('the pack goes on the stack of packs to use', stacked.length === pack.info.texture_packs.length && stacked.some(s => s.uuid === id && s.version === listed.version) && pack.stack.must_accept === false, short(pack.stack))

  // The item list every Bedrock player gets: vanilla's items and the plugin's two.
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const ruby = reg.find(i => i.name === 'gems:ruby'), wand = reg.find(i => i.name === 'gems:wand')
  const ids = new Set(reg.map(i => i.runtime_id))
  check('the plugin items are real Bedrock items of their own', ruby && wand && ruby.component_based && wand.component_based && ruby.runtime_id !== wand.runtime_id && ids.size === reg.length && reg.length > 2000,
    reg.length + ' items, ' + ids.size + ' ids ' + short(ruby && { id: ruby.runtime_id, c: ruby.component_based, v: ruby.version }) + ' ' + short(wand && { id: wand.runtime_id, c: wand.component_based, v: wand.version }))
  if (!ruby || !wand) return
  const full = v => JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)
  const rc = full(ruby.nbt), wc = full(wand.nbt)
  check('they carry their picture, name, stack size and look', rc.includes('"minecraft:icon"') && rc.includes('"flint_gems_ruby"') && rc.includes('"Ruby"') && wc.includes('"flint_gems_wand"') && wc.includes('"Magic Wand"') &&
    wc.includes('"minecraft:hand_equipped"') && wc.includes('"minecraft:glint"') && wc.includes('"minecraft:max_stack_size"') && !rc.includes('"minecraft:glint"'), wc.slice(0, 900))
  const creative = ((c.got.creative_content || [])[0] || {}).items || []
  const offered = id => creative.some(e => e.item && e.item.network_id === id)
  // Every plugin has a category with its name in each tab it has something in.
  const groups = ((c.got.creative_content || [])[0] || {}).groups || []
  const groupOf = id => { const e = creative.find(e => e.item && e.item.network_id === id); return e && groups[e.group_index] }
  check('they are in the creative inventory', offered(ruby.runtime_id) && offered(wand.runtime_id), creative.length + ' creative items')
  const rubyGroup = groupOf(ruby.runtime_id), oreId = (reg.find(i => i.name === 'gems:ruby_ore') || {}).runtime_id
  check('they are in the category of their plugin', rubyGroup && rubyGroup.category === 'items' && rubyGroup.name === 'gems:itemGroup.name' && groupOf(wand.runtime_id) === rubyGroup &&
    (groupOf(oreId) || {}).category === 'construction' && groupOf(oreId).name === 'gems:itemGroup.name', short(rubyGroup) + ' ' + short(groupOf(oreId)))

  // Blocks: StartGame lists them after the game's own data-driven blocks, each with what
  // the client needs to draw and dig it; their items are block items like vanilla's.
  const defs = start.block_properties || []
  const def = n => { const i = defs.findIndex(b => b.name === n); return i < 0 ? null : { at: i, nbt: full(defs[i].state) } }
  const oreDef = def('gems:ruby_ore'), blockDef = def('gems:ruby_block')
  const has = (d, ...parts) => d && parts.every(p => d.nbt.includes(p))
  // (twenty-nine of them, in the order of their ids: the crusher, the drive shaft, the gem cutter,
  // the pedestal, the block, the powered rail, the slab, the stairs, the wall, the bricks, the door,
  // the fence, the gate, the grate, the leaves, the log, the ore, the pane, the pillar, the plate, the
  // rail, the rod, the ruby rose, its bush, the rug, the sapling, the trapdoor, the wheat, the wind rose)
  const gems = defs.map(b => b.name).filter(n => n.startsWith('gems:'))
  check('the plugin blocks are in the block list of StartGame', oreDef && blockDef && blockDef.at >= 100 && gems.length === 29 && gems[4] === 'gems:ruby_block' && gems[16] === 'gems:ruby_ore' &&
    defs.filter(b => !/^(minecraft|graves|tongues|parlour):/.test(b.name)).length === 29, defs.length + ' blocks, ore at ' + (oreDef && oreDef.at) + ', block at ' + (blockDef && blockDef.at))
  check('they carry their look, hardness, tool and light', has(oreDef, '"minecraft:material_instances"', '"flint_gems_ruby_ore"', '"minecraft:destructible_by_mining"', '"minecraft:geometry.full_block"',
    '"minecraft:is_pickaxe_item_destructible"', '"minecraft:iron_tier_destructible"', '"requires_correct_tool_for_drops"') && !has(oreDef, '"minecraft:light_emission"') &&
    has(blockDef, '"flint_gems_ruby_block"', '"flint_gems_ruby_block_top"', '"minecraft:light_emission"', '"minecraft:stone_tier_destructible"') && /"value":\{"type":"float","value":3\}/.test(oreDef.nbt) &&
    /"value":\{"type":"float","value":5\}/.test(blockDef.nbt), short(oreDef && oreDef.nbt.slice(0, 1500)))
  const oreItem = reg.find(i => i.name === 'gems:ruby_ore'), blockItem = reg.find(i => i.name === 'gems:ruby_block')
  const oreHash = blockHash('gems:ruby_ore'), rubyBlockHash = blockHash('gems:ruby_block')
  const offeredBlock = (id, hash) => creative.some(e => e.item && e.item.network_id === id && (e.item.block_runtime_id >>> 0) === hash)
  check('their items are block items in the item list and the creative inventory', oreItem && blockItem && !oreItem.component_based && !blockItem.component_based &&
    offeredBlock(oreItem.runtime_id, oreHash) && offeredBlock(blockItem.runtime_id, rubyBlockHash),
    short(oreItem && { id: oreItem.runtime_id, c: oreItem.component_based, v: oreItem.version }) + ' ' + short(creative.filter(e => e.item && oreItem && e.item.network_id === oreItem.runtime_id)))
  if (!oreItem || !blockItem) return

  // /gems hands them out under those ids.
  await run('/clear')
  c.got.inventory_slot = []
  let r = await run('/gems', 900)
  const got = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id !== 0)
  const wandSlot = got.filter(p => p.item.network_id === wand.runtime_id).pop(), rubySlot = got.filter(p => p.item.network_id === ruby.runtime_id).pop()
  check("/gems gives the plugin's items under their own ids", r.some(t => t.includes('A magic wand, 8 rubies')) && wandSlot && wandSlot.item.count === 1 && rubySlot && rubySlot.item.count === 8,
    short(r) + ' ' + short(got.map(p => [p.slot, p.item.network_id, p.item.count])))
  const oreSlot = got.filter(p => p.item.network_id === oreItem.runtime_id).pop(), blockSlot = got.filter(p => p.item.network_id === blockItem.runtime_id).pop()
  check('the blocks arrive as block items', oreSlot && oreSlot.item.count === 4 && (oreSlot.item.block_runtime_id >>> 0) === oreHash && blockSlot && blockSlot.item.count === 4 &&
    (blockSlot.item.block_runtime_id >>> 0) === rubyBlockHash, short(got.map(p => [p.slot, p.item.network_id, p.item.count, p.item.block_runtime_id])) + ' hashes ' + oreHash + ' ' + rubyBlockHash)
  r = await run('/gems count')
  check('the plugin finds its items in an inventory by id', r.some(t => t.includes('You hold 8 rubies')), short(r))
  // An icon: a private-use character that the pack's glyph sheet gives a picture.
  check('the plugin\'s icon is a character with a picture in the pack\'s glyph sheet', png('font/glyph_E3.png') && r.some(t => t === '§dYou hold 8 rubies §f\ue300'),
    short(Object.keys(files)) + ' ' + short(r))
  r = await run('/execute if items entity BedPlug container.* minecraft:recovery_compass[minecraft:custom_data~{"flint:item":"gems:ruby"}]')
  check('the game holds them the same way for both editions', r.some(t => t.includes('Test passed. Count: 8')), short(r))
  if (!wandSlot || !rubySlot) return

  // Using the wand (a click in the air with it in the hand) spends a ruby.
  const use = at => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_air', trigger_type: 'player_input', block_position: { x: 0, y: 0, z: 0 }, face: 255, hotbar_slot: at.slot, hand: 'main_hand',
      held_item: at.item, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  c.got.text = []; c.got.mob_effect = []; c.got.inventory_slot = []
  use(wandSlot)
  await sleep(800)
  const left = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === ruby.runtime_id).pop()
  check('using the wand spends a ruby', tips().some(t => t.includes('Rubies left: 7')) && (c.got.mob_effect || []).length >= 1 && left && left.item.count === 7,
    short(tips()) + ' effects ' + (c.got.mob_effect || []).length + ' ' + short(left && [left.slot, left.item.count]))
  c.got.text = []
  use(rubySlot)
  await sleep(600)
  r = await run('/gems count')
  check('another item does not act as the wand', !tips().some(t => t.includes('Rubies left')) && r.some(t => t.includes('You hold 7 rubies')), short(tips()) + ' ' + short(r))
  await run('/effect clear BedPlug')
  if (blockSlot) await gemRecipes(c, run, { ruby: ruby.runtime_id, wand: wand.runtime_id, block: blockItem.runtime_id, blockSlot })
  if (oreSlot && blockSlot) await gemBlocks(c, run, eye, { ore: oreSlot, block: blockSlot, oreHash, rubyBlockHash, ruby: ruby.runtime_id, blockItem: blockItem.runtime_id, rid: BigInt(start.runtime_entity_id) })
  await gemUses(c, run, reg, files, eye, use, BigInt(start.runtime_entity_id))
  await gemBow(c, run, reg, files, eye, use, BigInt(start.runtime_entity_id))
  await gemWork(c, run, eye, reg, BigInt(start.runtime_entity_id))
  await gemSmithBrewLoot(c, run)
  await gemTurns(c, run, eye, defs, reg, BigInt(start.runtime_entity_id))
  await gemOpen(c, run, eye, defs, reg, files, BigInt(start.runtime_entity_id))
  await gemShapes(c, run, eye, defs, files)
  await gemCuts(c, run, eye, defs, files, reg, BigInt(start.runtime_entity_id))
  await gemDoors(c, run, eye, defs, files, reg, BigInt(start.runtime_entity_id))
  await gemFences(c, run, eye, defs, files, reg, BigInt(start.runtime_entity_id))
  await gemFlat(c, run, eye, defs, files, reg, BigInt(start.runtime_entity_id))
  await gemMachine(c, run, eye)
  await gemCrusher(c, run, reg, eye)
  await gemWater(c, run, eye, defs)
  await gemStructure(c, run, eye)
  await gemCart(c, run, eye, BigInt(start.runtime_entity_id))
  await gemHolders(c, run, eye)
  await gemTaps(c, run, eye)
  await gemRose(c, run, defs, files, eye)
  await gemPlants(c, run, reg, defs, files, eye, BigInt(start.runtime_entity_id))
  await gemTrees(c, run, reg, defs, files, eye, BigInt(start.runtime_entity_id))
  await gemTraits(c, run, reg)
  await gemCog(c, run, files, eye)
  await gemRide(c, run, eye, BigInt(start.runtime_entity_id))
  await gemSteer(c, run, eye)
  await gemShield(c, run, eye, files)
  await run('/clear')

  // A player whose game does not fetch the pack plays all the same.
  const g = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'NoPackBed', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  let spawned = false
  g.on('spawn', () => { spawned = true })
  g.on('error', () => {})
  for (let i = 0; i < 60 && !spawned; i++) await sleep(100)
  check('a player who skips the pack still joins', spawned, '')
  try { g.close() } catch (e) {}
  await sleep(300)
}

// The gems plugin's items that do things by themselves: the item list tells the game
// what each one is (a pickaxe that digs like iron, a sword, a helmet worn on the head, a
// food), the pack draws the helmet on whoever wears it, and the candied ruby is eaten.
async function gemUses(c, run, reg, files, eye, use, rid) {
  const full = v => JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)
  const item = n => reg.find(i => i.name === `gems:${n}`)
  const [pick, sword, helmet, sweet] = ['ruby_pickaxe', 'ruby_sword', 'ruby_helmet', 'candied_ruby'].map(item)
  if (!pick || !sword || !helmet || !sweet) { check('the items that do things are in the item list', false, ''); return }
  const pc = full(pick.nbt), sc = full(sword.nbt), hc = full(helmet.nbt), fc = full(sweet.nbt)
  check('the pickaxe digs like an iron one and wears down', pc.includes('"minecraft:digger"') && pc.includes("minecraft:is_pickaxe_item_destructible") && pc.includes('"minecraft:iron_tier"') &&
    /"max_durability":\{"type":"int","value":800\}/.test(pc) && pc.includes('"minecraft:is_pickaxe"'), pc.slice(0, 1600))
  check('the sword hits for 9 and breaks nothing in creative mode', /"minecraft:damage":\{"type":"compound","value":\{"value":\{"type":"short","value":9\}/.test(sc) &&
    /"can_destroy_in_creative":\{"type":"byte","value":0\}/.test(sc) && sc.includes('"minecraft:is_sword"'), sc.slice(0, 1600))
  check('the helmet is worn on the head with 3 armour points', hc.includes('"slot.armor.head"') && /"protection":\{"type":"int","value":3\}/.test(hc) && hc.includes('"minecraft:is_armor"'), hc.slice(0, 1600))
  check('the candied ruby is food that takes 24 ticks', /"nutrition":\{"type":"int","value":6\}/.test(fc) && /"use_duration":\{"type":"int","value":24\}/.test(fc) && fc.includes('"minecraft:is_food"'), fc.slice(0, 1600))
  let att = {}
  try { att = JSON.parse(files['attachables/flint_gems_ruby_helmet.json'])['minecraft:attachable'].description } catch (e) {}
  check("the pack draws the helmet with vanilla's iron helmet", att.identifier === 'gems:ruby_helmet' && att.textures && att.textures.default === 'textures/models/armor/iron_1' &&
    att.geometry && att.geometry.default === 'geometry.humanoid.armor.helmet', short(att))
  // The crown has a picture of its own when worn; /gems crown calls a zombie that wears it.
  const crown = item('ruby_crown')
  try { att = JSON.parse(files['attachables/flint_gems_ruby_crown.json'])['minecraft:attachable'].description } catch (e) { att = {} }
  const look = (att.textures || {}).default
  check('the pack draws the crown with its own picture', att.identifier === 'gems:ruby_crown' && look === 'textures/models/armor/flint_gems_ruby_crown' && files[`${look}.png`], short(att))
  c.got.mob_armor_equipment = []
  const called = await run('/gems crown', 700)
  const king = (called.join(' ').match(/entity (\d+)/) || [])[1]
  const armour = (c.got.mob_armor_equipment || []).filter(p => String(p.runtime_entity_id) === king).pop()
  check('a Bedrock player sees the crown on the zombie', crown && armour && armour.helmet && armour.helmet.network_id === crown.runtime_id, short(called) + ' ' + short(armour) + ' ' + short(crown && crown.runtime_id))
  await run('/kill @e[type=zombie]')
  // A mob of the plugin's own that looks like a person: to Bedrock it is a player, whose skin
  // comes on a player list entry. It walks to whoever called it.
  await run(`/tp BedPlug ${eye.x} ${eye.y - 1.62} ${eye.z}`, 400)
  c.got.add_player = []; c.got.mob_equipment = []; skins.length = 0
  const knight = await run('/gems knight', 900)
  // Its skin goes out with the client's next movements (a game sends one each tick).
  for (let i = 0; i < 4; i++) { input(c, eye); await sleep(50) }
  const who = (knight.join(' ').match(/entity (\d+)\) is on the way/) || [])[1]
  const body = (c.got.add_player || []).find(p => String(p.runtime_id) === who)
  // (One in twenty is left-handed, as mobs are: Bedrock is told of what it holds in the other hand.)
  const blade = item('ruby_sword').runtime_id
  const armed = body && [body.held_item, ...(c.got.mob_equipment || []).filter(p => String(p.runtime_entity_id) === who).map(p => p.item)].some(i => i.network_id === blade)
  check('a mob with a skin of its own is a person to a Bedrock player', body && body.username === '' && armed && skins.some(b => b.includes(Buffer.from('gems:ruby_knight'))),
    short(knight) + ' ' + short(body) + ' ' + skins.length)
  let near = false
  for (let i = 0; i < 24 && !near; i++) {
    near = (await run('/execute if entity @e[type=gems:ruby_knight,distance=..1.2]', 400)).some(t => t.includes('passed'))
  }
  check('and comes when it is called', near)
  await run('/kill @e[type=gems:ruby_knight]')
  await run('/kill @e[type=item]')
  await gemBeetle(c, run, files, reg)
  // Eating it at full hunger (it is always edible): one fewer, and Speed.
  await run('/clear')
  const mode = await run('/gamemode survival BedPlug')
  c.got.inventory_slot = []
  await run('/give BedPlug gems:candied_ruby 4', 700)
  const slot = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === sweet.runtime_id).pop()
  if (!slot) { check('the candied ruby is given', false, short(c.got.inventory_slot)); return }
  c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
  await sleep(200)
  c.got.mob_effect = []; c.got.inventory_slot = []
  use(slot)
  await sleep(1900)
  const r = await run('/effect clear BedPlug minecraft:speed')
  const left = await run('/clear BedPlug gems:candied_ruby 0')
  check('a full player eats the candied ruby: one fewer, and Speed', left.some(t => t.includes('Found 3 matching')) && r.some(t => t.includes('Removed')),
    short(left) + ' ' + short(r) + ' effects ' + (c.got.mob_effect || []).length + ' ' + short(mode))
  await run('/gamemode creative BedPlug')
  await run('/clear')
}

// The gems plugin's blocks in the world, as a Bedrock player meets them. To the game
// they are blocks like any other: it draws them from the pack, knows how hard they are,
// and digs them itself; the server checks the digging against the same numbers.
async function gemBlocks(c, run, eye, g) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const ore = { x: fx, y: fy, z: fz - 2 }, block = { x: fx - 1, y: fy, z: fz - 2 }
  const at = (p, q) => p.position.x === q.x && p.position.y === q.y && p.position.z === q.z
  const updates = q => (c.got.update_block || []).filter(p => at(p, q) && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  const air = blockHash('minecraft:air')
  await run(`/fill ${fx - 2} ${fy} ${fz - 3} ${fx + 1} ${fy + 2} ${fz - 1} minecraft:air`)
  await run(`/fill ${fx - 2} ${fy - 1} ${fz - 3} ${fx + 1} ${fy - 1} ${fz - 1} minecraft:grass_block`)
  await run(`/tp BedPlug ${eye.x} ${fy} ${eye.z}`)
  for (let i = 0; i < 4; i++) { input(c, eye); await sleep(50) }

  // Placing: a click on the top of the ground with the block's item in the hand.
  const place = (slot, on) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: on, face: 1, hotbar_slot: slot.slot, hand: 'main_hand',
      held_item: slot.item, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  c.got.update_block = []; c.got.text = []
  place(g.ore, { x: ore.x, y: ore.y - 1, z: ore.z })
  await sleep(400)
  place(g.block, { x: block.x, y: block.y - 1, z: block.z })
  await sleep(400)
  const placedOre = updates(ore), placedBlock = updates(block)
  let r = await run(`/execute if block ${ore.x} ${ore.y} ${ore.z} gems:ruby_ore`)
  check('a plugin block is placed with its item and sent under its own id', placedOre.length >= 1 && placedOre.every(h => h === g.oreHash) && placedBlock.length >= 1 && placedBlock.every(h => h === g.rubyBlockHash) &&
    r.some(t => t.includes('Test passed')), short(placedOre) + ' ' + short(placedBlock) + ' want ' + g.oreHash + ' ' + g.rubyBlockHash + ' ' + short(r))
  // A second block of ruby on the first: the plugin hears of it by the block's name.
  c.got.text = []
  place(g.block, block)
  await sleep(500)
  const tip = (c.got.text || []).filter(t => t.type === 'tip' || t.type === 'jukebox_popup' || t.type === 'popup').map(t => t.message)
  check('the plugin hears its block being placed by name', tip.some(t => t.includes('A ruby pillar!')), short(c.got.text))
  await run(`/setblock ${block.x} ${block.y + 1} ${block.z} minecraft:air`)

  // Digging in survival with an iron pickaxe. The game digs by itself and says when it
  // is through; the server counts with the block's own hardness. Ruby ore (hardness 3)
  // takes 15 ticks: a break claimed after 5 happens when the 15 are over, and drops rubies.
  await run('/kill @e[type=item]')
  await run('/effect give BedPlug minecraft:resistance 60 4 true') // flat worlds are full of slimes
  await run('/gamemode survival')
  await run('/item replace entity BedPlug hotbar.0 with minecraft:iron_pickaxe')
  const none = { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }
  c.queue('mob_equipment', { runtime_entity_id: g.rid, item: none, slot: 0, selected_slot: 0, window_id: 'inventory' })
  await sleep(300)
  // Dig at `pos`, claim the break after `claim` ticks; the time until the server broke it.
  const dig = async (pos, claim) => {
    c.got.update_block = []; c.got.add_item_entity = []
    const act = a => ({ block_action: [{ action: a, position: pos, face: 1 }] })
    const t0 = Date.now()
    let took = null
    input(c, eye, act('start_break'))
    for (let i = 1; i < 80 && took === null; i++) {
      await sleep(50)
      input(c, eye, i < claim ? act('crack_break') : i === claim ? act('predict_break') : {})
      if (updates(pos).includes(air)) took = Date.now() - t0
    }
    await sleep(400)
    return took
  }
  let took = await dig(ore, 5)
  let drops = (c.got.add_item_entity || []).map(p => p.item.network_id)
  check('ruby ore is dug at its own speed and drops rubies', took !== null && took > 550 && took < 1300 && drops.length >= 1 && drops.every(id => id === g.ruby), took + ' ms, drops ' + short(drops) + ' ruby ' + g.ruby)
  // The block of ruby (hardness 5, 25 ticks) drops itself.
  took = await dig(block, 24)
  drops = (c.got.add_item_entity || []).map(p => p.item.network_id)
  check('the block of ruby takes longer and drops itself', took !== null && took > 1100 && took < 1900 && drops.length === 1 && drops[0] === g.blockItem, took + ' ms, drops ' + short(drops) + ' block item ' + g.blockItem)
  await run('/gamemode creative')
  await run('/kill @e[type=item]')
  await run('/effect clear BedPlug')
}

// The menus plugin: forms to answer, a boss bar and a sidebar, as a Bedrock player gets
// them. The answers are written the way the game writes them.
async function menus(c, run) {
  const order = []
  c.on('packet', des => { if (['modal_form_request', 'clientbound_close_form'].includes(des.data.name)) order.push(des.data.name) })
  const open = async (cmd) => {
    c.got.modal_form_request = []
    const r = await run(cmd, 600)
    const f = (c.got.modal_form_request || []).pop()
    let form = {}
    try { form = f ? JSON.parse(f.data) : {} } catch (e) { form = { broken: f.data } }
    return { r, id: f ? f.form_id : -1, form }
  }
  // `data` is the answer's JSON text; null is a form closed without an answer.
  const answer = async (id, data, ms) => {
    c.got.text = []
    c.queue('modal_form_response', data === null ? { form_id: id, has_response_data: false, has_cancel_reason: true, cancel_reason: 'closed' } : { form_id: id, has_response_data: true, data, has_cancel_reason: false })
    await sleep(ms || 500)
    return (c.got.text || []).map(t => t.message)
  }
  await run('/gamemode creative'); await run('/clear')

  // A menu of buttons.
  let f = await open('/kits')
  check('/kits opens a form with the kits as buttons', f.form.type === 'form' && f.form.title === 'Starter kits' && f.form.content === 'Pick the kit you want.'
    && short((f.form.buttons || []).map(b => b.text)) === short(['Miner', 'Farmer', 'Builder'])
    && short(f.form.buttons.map(b => b.image && b.image.type + ' ' + b.image.data)) === short(['items/iron_pickaxe', 'items/seeds_wheat', 'blocks/planks_oak'].map(p => 'path textures/' + p)), short(f.form))
  const wrong = (await answer(f.id, '7', 300)).concat(await answer(f.id + 100, '1', 300))
  const picked = await answer(f.id, '1\n')
  const again = await answer(f.id, '0', 300)
  const seeds = await run('/clear BedPlug minecraft:wheat_seeds 0')
  check('the button that was pressed gives its kit, once', !wrong.length && short(picked) === short(['§aYou picked the Farmer kit']) && !again.length && seeds.some(t => t.includes('16')),
    short([wrong, picked, again, seeds]))

  // A yes-or-no question.
  f = await open('/leave-kit')
  const yes = await answer(f.id, 'true\n')
  check('/leave-kit asks a question and hears the answer', f.form.type === 'modal' && f.form.title === 'Leave your kit?' && f.form.content === "Your kit's items are taken away."
    && f.form.button1 === 'Yes, take them' && f.form.button2 === 'No, keep them' && short(yes) === short(['Took 16 kit items back']), short(f.form) + ' ' + short(yes))
  f = await open('/leave-kit')
  const no = await answer(f.id, null)
  check('closing a question means no', short(no) === short(['You keep your kit']), short(no))

  // A game with another screen up (the chat just after a command) is busy: that is no answer.
  f = await open('/leave-kit')
  c.got.modal_form_request = []; c.got.text = []
  c.queue('modal_form_response', { form_id: f.id, has_response_data: false, has_cancel_reason: true, cancel_reason: 'busy' })
  await sleep(700)
  const asked = c.got.modal_form_request || []
  const quiet = !(c.got.text || []).length
  const after = await answer(f.id, null)
  check('a form the game was too busy for is shown again', asked.length === 1 && asked[0].form_id === f.id && quiet && short(after) === short(['You keep your kit']), short(asked) + ' ' + short(after))

  // Fields to fill in.
  f = await open('/profile')
  const rows = f.form.content || []
  check('/profile opens a form with a text line, a switch, a choice and a slider', f.form.type === 'custom_form' && f.form.title === 'Your profile' && f.form.submit === 'Save'
    && short(rows.map(x => [x.type, x.text])) === short([['label', 'Tell the others who you are.'], ['input', 'Nickname'], ['toggle', 'Show my nickname'], ['dropdown', 'Favourite colour'], ['slider', 'Level']])
    && rows[1].placeholder === 'Steve' && rows[2].default === true && short(rows[3].options) === short(['Red', 'Green', 'Blue']) && rows[3].default === 1
    && short([rows[4].min, rows[4].max, rows[4].step, rows[4].default]) === short([1, 10, 1, 3]), short(f.form))
  const bad = await answer(f.id, '[null,"Bot",false,9,7]', 300)
  const saved = await answer(f.id, '[null,"Bot",false,2,7.0]\n')
  check('what was filled in reaches the plugin', !bad.length && short(saved) === short(['Saved: Bot, hidden, Blue, level 7']), short([bad, saved]))
  f = await open('/profile')
  const kept = ((f.form.content || [])[1] || {}).default
  // Game versions that leave labels out of the answer are read too.
  const bare = await answer(f.id, '["Bedrock",true,0,4]')
  check('the next form starts with what the plugin remembered', kept === 'Bot' && short(bare) === short(['Saved: Bedrock, shown, Red, level 4']), short([kept, bare]))
  f = await open('/profile')
  const closed = await answer(f.id, null)
  check('closing a form tells the plugin', short(closed) === short(['§7Never mind then']), short(closed))

  // One form at a time: a new one closes the one before, which is answered "closed".
  const first = await open('/kits')
  order.length = 0
  const second = await open('/kits')
  const stale = await answer(first.id, '0', 300)
  const last = await answer(second.id, null)
  check('a new form takes the place of the open one', short(order) === short(['clientbound_close_form', 'modal_form_request']) && second.r.includes('§7Never mind then') && second.id !== first.id
    && !stale.length && short(last) === short(['§7Never mind then']), short([order, second.r, first.id, second.id, stale, last]))

  // A boss bar and a sidebar (the text around the player list is Java's alone).
  const lines = () => (c.got.set_score || []).flatMap(p => p.entries).map(e => e.entry_type === 'remove' ? ['remove', Number(e.scoreboard_id)] : [e.custom_name, e.objective_name, e.score])
  const ids = () => Object.fromEntries((c.got.set_score || []).flatMap(p => p.entries).filter(e => e.entry_type !== 'remove').map(e => [e.custom_name, Number(e.scoreboard_id)]))
  c.got.boss_event = []; c.got.set_display_objective = []; c.got.set_score = []; c.got.remove_objective = []
  const r = await run('/hud', 500)
  const bar = (c.got.boss_event || [])[0] || {}
  check('/hud shows a blue boss bar', r.includes('HUD on') && bar.type === 'show_bar' && bar.title === '§bCharging: 00%' && bar.progress === 0 && bar.color === 'blue', short(c.got.boss_event) + ' ' + short(r))
  const shown = (c.got.set_display_objective || []).map(p => [p.display_slot, p.objective_name, p.display_name, p.criteria_name, p.sort_order])
  const drawn = lines().sort((a, b) => b[2] - a[2])
  check('and a sidebar with its lines, top down', short(shown) === short([['sidebar', 'flint.sidebar', '§6§lFlint', 'dummy', 1]])
    && short(drawn) === short([['Player: §aBedPlug', 'flint.sidebar', 4], ['Charge: 00%', 'flint.sidebar', 3], ['§r', 'flint.sidebar', 2], ['play.example.org', 'flint.sidebar', 1]]),
    short(shown) + ' ' + short(drawn))
  const was = ids()['Charge: 00%']
  c.got.boss_event = []; c.got.set_display_objective = []; c.got.set_score = []
  await sleep(1300)
  const moved = (c.got.boss_event || []).map(b => [b.type, b.title, Math.round(b.progress * 10)])
  const now = lines()
  check('the plugin\'s timer moves them, and only the line that changed is sent again', moved.some(b => b[0] === 'set_bar_title' && b[1] === '§bCharging: 10%') && moved.some(b => b[0] === 'set_bar_progress' && b[2] === 1)
    && now.some(l => short(l) === short(['Charge: 10%', 'flint.sidebar', 3])) && now.some(l => short(l) === short(['remove', was])) && !now.some(l => String(l[0]).startsWith('Player'))
    && !(c.got.set_display_objective || []).length, short(moved) + ' ' + short(now) + ' was ' + was)
  c.got.boss_event = []; c.got.remove_objective = []
  const off = await run('/hud off', 500)
  const hidden = (c.got.boss_event || []).map(b => b.type), gone = (c.got.remove_objective || []).map(p => p.objective_name)
  c.got.boss_event = []; c.got.set_score = []; c.got.set_display_objective = []
  await sleep(1300)
  check('/hud off takes them away, and they stay away', off.includes('HUD off') && short(hidden) === short(['hide_bar']) && short(gone) === short(['flint.sidebar'])
    && !(c.got.boss_event || []).length && !(c.got.set_score || []).length && !(c.got.set_display_objective || []).length, short([off, hidden, gone, c.got.boss_event, c.got.set_score]))
}

// The menus plugin's item menu: a chest-like screen whose items are buttons.
// The menus plugin's toast and book: a toast is a packet of its own on Bedrock; a book,
// which the game opens only from the player's own hand, comes as its pages in a window.
// The bank plugin: coins kept in the plugin's own database.
async function bank(c, run) {
  let r = await run('/bank')
  check('/bank opens an account in the plugin database', r.includes('§6You have 100 coins'), short(r))
  r = await run('/bank pay BedPlug 5')
  check('a player cannot pay themselves', r.includes('§cYou cannot pay yourself'), short(r))
  r = await run('/bank top')
  check('/bank top reads the database', r.includes('§61. §eBedPlug §f100'), short(r))
}

// Plugins that need each other (the bakery takes its coins from the bank), and an owner who
// switches them off and on from inside the game.
async function care(c, run, cmds) {
  await run('/clear')
  let r = await run('/bread 2', 900)
  check('one plugin sells for the coins of another', r.some(t => t.includes('2 bread for 6 coins')), short(r))
  r = await run('/showcase:hello')
  check("a command goes by its plugin's name too", r.some(t => t.includes('Hello, BedPlug!')), short(r))
  r = await run('/plugins check', 15000, 'Nothing would change')
  check('/plugins check finds nothing to change', r.some(t => t.includes('Nothing would change')), short(r))
  r = await run('/plugins times', 900)
  check('what the plugins take is told on the console alone', r.some(t => t.includes("told on the server's console")) && !r.some(t => / ms/.test(t)), short(r))
  r = [...await run('/plugins bank', 900), ...await run('/plugins forbid bank network', 900), ...await run('/plugins bank', 900), ...await run('/plugins allow bank network', 900)]
  check('/plugins says what a plugin may do, forbids it and allows it again',
    ['It may use the network', 'bank may not use the network', 'You do not let it use the network', 'bank may use the network'].every(w => r.some(t => t.includes(w))), short(r))
  r = ((cmds().find(d => d.name === 'plugins') || {}).overloads || []).map(o => o.parameters.map(p => p.parameter_name).join(' '))
  check('and the game knows how that is written', r.includes('plugins plugin what'), short(r))
  // One plugin starts anew: what another one has on the screen stays there and moves on.
  if ((await run('/plugins')).join(' ').includes('menus')) {
    const bars = () => (c.got.boss_event || []).map(b => b.type)
    await run('/hud', 500)
    c.got.boss_event = []
    r = await run('/plugins reload bank', 15000, 'went on')
    await sleep(1300)
    const stays = bars()
    check('/plugins reload bank leaves the other plugins alone', r.some(t => t.includes('Restarted bank and bakery (it uses bank). ')) && stays.some(t => t.startsWith('set_bar_')) && !stays.includes('hide_bar'), short([r, stays]))
    c.got.boss_event = []
    r = await run('/plugins reload menus', 15000, 'went on')
    await sleep(1300)
    const gone = bars()
    check('and what a plugin shows ends with it', r.some(t => t.includes('Restarted menus. ')) && gone[gone.length - 1] === 'hide_bar', short([r, gone]))
    r = await run('/plugins reload changed', 15000, 'changed')
    check('/plugins reload changed finds nothing to do', r.some(t => t.includes('Nothing has changed: all ')), short(r))
  }
  r = await run('/plugins off bank', 15000, 'bakery does not run')
  await sleep(1000)
  check('a plugin whose need is switched off stays off, and the owner reads why',
    r.some(t => t.includes('bakery does not run: it needs economy, and bank is switched off')) && !cmds().some(d => d.name === 'bread'), short(r))
  await run('/plugins on bank', 100)
  for (let i = 0; i < 150 && !cmds().some(d => d.name === 'bread'); i++) await sleep(100)
  const there = cmds().some(d => d.name === 'bread')
  r = await run('/bread', 900)
  check('and comes back with it', there && r.some(t => t.includes('1 bread for 3 coins')), short(r))
}

// The atlas plugin: a map of the land drawn by a plugin, on a Bedrock player's screen and as an
// item.
async function atlas(c, run, pack, eye) {
  await run('/clear')
  // Gold on the grass five blocks east and three south of the player.
  await run('/setblock ~5 ~-1 ~3 minecraft:gold_block')
  // On the screen it is a title with a mark, whose characters are pixels: the pack that came
  // with it has a picture for each. A real title's words go below it, as a
  // subtitle with a mark; one too long for that keeps its time, and the picture waits.
  const sheets = {}
  for (const p of pack.all) for (const [n, f] of Object.entries(unzip(Buffer.concat(p.chunks.map(x => Buffer.from(x.payload)))))) sheets[n] = f
  const pictures = () => (c.got.set_title || []).filter(t => t.text.startsWith('flint_pic_r_')).map(t => t.text.slice(12).split('\n').map(l => [...l].map(x => x.codePointAt(0))))
  const pixel = (rows, x, y) => {
    const n = (rows[y] || [])[x], img = n && pngPixels(sheets[`font/glyph_${(n >> 8).toString(16).toUpperCase()}.png`])
    return img ? img((n & 15) * 16 + 4, (n >> 4 & 15) * 16 + 4) : []
  }
  c.got.set_title = []; c.got.boss_event = []
  let r = await run('/atlas', 900)
  let shown = pictures()
  const near = (a, b) => a.length === 4 && b.every((v, i) => Math.abs(v - a[i]) <= 12)
  const land = [shown.length && pixel(shown[0], 32 + 5, 4 + 32 + 3), shown.length && pixel(shown[0], 32 + 5, 4 + 32 + 5)]
  check("/atlas draws the land on a Bedrock player's screen", shown.length >= 1 && shown[0].length === 68 && near(land[0], [0xfa, 0xee, 0x4d]) && near(land[1], [0x7f, 0xb2, 0x38]) && !c.got.boss_event.length,
    short(r) + ' ' + shown.map(s => s.length + 'x' + (s[10] || []).length) + ' ' + short(land))
  await run('/title @s times 0 20 0', 100)
  c.got.set_title = []
  await run('/title @s subtitle "and there"', 50)
  await run('/title @s title "Look here"', 1500)
  const words = c.got.set_title.map(t => t.text), said = words.findIndex(t => t.startsWith('flint_pic_t_Look here\n'))
  check('a short title stands beside a picture, for its time', said >= 0 && words[said].includes('and there') && words[said + 1].startsWith('flint_pic_r_') && words[said + 1].length > 1000 && !words.includes('Look here') && words.slice(said + 1).includes(''), short(words.map(t => t.slice(0, 40))))
  c.got.set_title = []
  await run('/title @s title "Look here, for this is more than stands beside it"', 50)
  await run('/atlas off', 600)
  const early = pictures().length
  await sleep(1200)
  shown = pictures()
  check('a picture waits for a real title, and goes away when it is hidden', c.got.set_title.some(t => t.text.includes('Look here')) && !early && shown.length === 1 && short(shown[0]) === '[[]]', early + ' ' + short(shown))

  // Over the whole screen. The movement keys (or the stick) move the map, and sneaking closes it.
  const full = () => (c.got.set_title || []).filter(t => t.text.startsWith('flint_pic_f_')).map(t => t.text.slice(12).split('\n').map(l => [...l].map(x => x.codePointAt(0))))
  c.got.set_title = []
  r = await run('/atlas full', 700)
  shown = full()
  const wide = shown.length && shown[0].length === 120 && shown[0].every(l => l.length === 240)
  const spot = wide ? [pixel(shown[0], 120, 60), pixel(shown[0], 120 + 5, 60 + 3), pixel(shown[0], 120 + 5, 60 + 5)] : []
  check('/atlas full covers the screen of a Bedrock player with the land', wide && near(spot[0], [0xff, 0xff, 0xff]) && near(spot[1], [0xfa, 0xee, 0x4d]) && near(spot[2], [0x7f, 0xb2, 0x38]) && r.some(t => t.includes('sneak or jump')),
    short(r) + ' ' + shown.map(s => s.length + 'x' + (s[10] || []).length) + ' ' + short(spot))
  c.got.set_title = []
  for (let i = 0; i < 20; i++) { input(c, eye, { move_vector: { x: -1, z: 0 }, analogue_move_vector: { x: -1, z: 0 }, raw_move_vector: { x: -1, z: 0 }, input_data: ['vertical_collision', 'right'] }); await sleep(50) }
  const moved = full()
  c.got.set_title = []
  for (let i = 0; i < 4; i++) { input(c, eye, { input_data: ['vertical_collision', 'sneaking', 'sneak_down'] }); await sleep(50) }
  for (let i = 0; i < 6; i++) { input(c, eye); await sleep(50) }
  const gone = full()
  check('the stick moves it, at most seven times a second, and sneaking closes it', moved.length >= 3 && moved.length <= 8 && JSON.stringify(moved[0]) !== JSON.stringify(moved[moved.length - 1]) && gone.length && short(gone[gone.length - 1]) === short([[]]),
    moved.length + ' ' + short(gone.map(s => s.length)))

  c.got.clientbound_map_item_data = []; c.got.inventory_slot = []; c.got.boss_event = []
  r = await run('/atlas item', 1500)
  const item = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id !== 0).pop()
  const m = item && /"map_uuid":\{"type":"long","value":\[(-?\d+),(-?\d+)\]\}/.exec(JSON.stringify(item.item.extra.nbt || {}).replace(/\s/g, ''))
  check('/atlas item gives a Bedrock player a map, and no boss bar', m && !(c.got.boss_event || []).length, short(r) + ' ' + short(item))
  const whole = (c.got.clientbound_map_item_data || []).filter(p => (p.pixels || []).length === 16384).pop()
  // Two pixels a block, the player in the middle; red is the lowest byte.
  const at = (dx, dz) => whole && '#' + [0, 8, 16].map(s => (Number(whole.pixels[(64 + dz * 2) * 128 + 64 + dx * 2]) >>> s & 255).toString(16).padStart(2, '0')).join('')
  check('the map has the colours of the land the plugin read', at(5, 3) === '#faee4d' && at(5, 5) === '#7fb238', at(5, 3) + ' ' + at(5, 5))
  await run('/setblock ~5 ~-1 ~3 minecraft:grass_block')
}

async function notices(c, run) {
  const order = []
  c.on('packet', des => { if (['modal_form_request', 'clientbound_close_form'].includes(des.data.name)) order.push(des.data.name) })
  c.got.toast_request = []
  await run('/toast', 500)
  const toasts = (c.got.toast_request || []).map(t => [t.title, t.message])
  const r = await run('/toast minecraft:nothing', 500)
  check('/toast shows a Bedrock player a toast with both lines', short(toasts) === short([['§6Kit ready', 'Type /kits to pick it']]) && (c.got.toast_request || []).length === 1
    && r.some(t => t.replace(/§r/g, '') === '§cunknown item minecraft:nothing'), short(toasts) + ' ' + short(r))

  // A book lies on a lectern that only this player's game is told of, and its screen opens there. Nothing is given.
  const clear = () => { for (const k of ['update_block', 'block_entity_data', 'container_open', 'container_close', 'inventory_content', 'inventory_slot']) c.got[k] = [] }
  const air = blockHash('minecraft:air') | 0
  const lectern = () => ((c.got.block_entity_data || []).filter(p => p.nbt.value.id && p.nbt.value.id.value === 'Lectern').pop())
  const told = l => { try { const t = l.nbt.value.book.value.tag.value; return { page: l.nbt.value.page.value, pages: t.pages.value.value.map(p => p.text.value), title: t.title.value, author: t.author.value } } catch (e) { return {} } }
  const lies = at => (c.got.update_block || []).filter(p => p.layer === 0 && short(p.position) === short(at)).map(p => p.block_runtime_id)
  clear(); c.got.modal_form_request = []
  await run('/rules', 900)
  const l = lectern() || { nbt: { value: {} } }
  const open = (c.got.container_open || [])[0] || {}
  const pages = ['§lRules§r\n\n1. Be kind.\n2. No griefing.\n3. Have fun.', 'Kits\n\n/kits hands out a starter kit.\n/leave-kit gives it back.', 'That is all.\n\n§2Close the book to play.']
  // Closing whatever screen was open may send empty slots again; no item may come.
  const given = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id !== 0).concat((c.got.inventory_content || []).filter(p => (p.input || []).some(i => i.network_id !== 0)))
  check('/rules opens a book of three pages, and gives nothing', open.window_type === 'lectern' && short(open.coordinates) === short(l.position)
    && short(told(l)) === short({ page: 0, pages, title: 'Server rules', author: 'Flint' }) && lies(l.position).some(b => b !== air) && !given.length && !c.got.modal_form_request.length, short(open) + ' ' + short(l) + ' ' + short(given))
  c.got.block_entity_data = []
  c.queue('lectern_update', { page: 2, page_count: 3, position: l.position })
  await sleep(300)
  check('its pages turn', short(told(lectern())) === short({ page: 2, pages, title: 'Server rules', author: 'Flint' }), short(c.got.block_entity_data))
  clear(); c.got.text = []
  c.queue('container_close', { window_id: open.window_id, window_type: 'lectern', server: false })
  await sleep(500)
  check('closed, the lectern is gone and nobody hears of it', short(lies(l.position)) === short([air]) && (c.got.container_close || []).some(p => p.window_id === open.window_id) && !(c.got.text || []).length,
    short(c.got.update_block) + ' ' + short(c.got.container_close) + ' ' + short(c.got.text))
  // A form that is open goes when the book comes, and its plugin hears that it closed. And the book goes when a form comes.
  await run('/kits', 500)
  order.length = 0; clear()
  const second = await run('/rules', 900)
  const again = (c.got.container_open || [])[0] || {}
  check('a book closes the form that was open', short(order) === short(['clientbound_close_form']) && again.window_type === 'lectern' && second.includes('§7Never mind then'), short(order) + ' ' + short(second))
  order.length = 0; c.got.container_close = []
  await run('/kits', 900)
  check('a form closes the book that was open', (c.got.container_close || []).some(p => p.window_id === again.window_id && p.server) && short(order) === short(['modal_form_request']), short(order) + ' ' + short(c.got.container_close))
  c.queue('modal_form_response', { form_id: (c.got.modal_form_request || []).pop().form_id, has_response_data: false, has_cancel_reason: true, cancel_reason: 'closed' })
  await sleep(300)
}

// The gems plugin's recipes: in the crafting data under the plugin items' own ids, and
// crafted at the inventory's grid like any other recipe.
async function gemRecipes(c, run, ids) {
  const cd = (c.got.crafting_data || [])[0]
  const shapeless = (cd && cd.shapeless_recipes) || [], shaped = (cd && cd.shaped_recipes) || []
  const outIs = (r, id, n) => r.output && r.output[0] && r.output[0].network_id === id && r.output[0].count === n
  const fromBlock = shapeless.find(r => outIs(r, ids.ruby, 9) && r.input.length === 1 && r.input[0].name === 'gems:ruby_block')
  const toBlock = shaped.find(r => outIs(r, ids.block, 1) && r.width === 3 && r.height === 3 && r.input.every(i => i.name === 'gems:ruby'))
  const wand = shaped.find(r => outIs(r, ids.wand, 1) && r.width === 2 && r.height === 2 && r.input.some(i => i.name === 'minecraft:stick:0'))
  const cut = shapeless.find(r => outIs(r, ids.ruby, 2) && r.block === 'stonecutter' && r.input.length === 1 && r.input[0].name === 'minecraft:redstone_block')
  check('the plugin\'s recipes are in the crafting data with its items under their own ids', fromBlock && toBlock && wand && cut,
    short([fromBlock && fromBlock.network_id, toBlock && toBlock.network_id, wand && wand.input, cut && cut.block]))
  // The game's recipes that ask for logs take the plugin's: three in a campfire in every mix with the
  // game's, four in a smoker too, and one that becomes charcoal.
  const itemId = n => ((((c.got.item_registry || [])[0] || {}).itemstates || []).find(i => i.name === n) || {}).runtime_id
  const rubies = r => r.input.filter(i => i.name === 'gems:ruby_log').length
  const mixes = n => shaped.filter(r => r.output[0].network_id === itemId(n)).map(rubies).sort()
  const coal = shapeless.filter(r => r.output[0].network_id === itemId('minecraft:charcoal') && r.block === 'furnace').map(rubies).sort()
  check('the game\'s recipes for logs take a plugin\'s log', short([mixes('minecraft:campfire'), mixes('minecraft:smoker'), coal])
    === short([[0, 1, 1, 1, 2, 2, 2, 3], [0, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 4], [0, 1]]), short([mixes('minecraft:campfire'), mixes('minecraft:smoker'), coal]))
  if (!fromBlock) return
  let nextReq = -301
  const request = async actions => {
    const id = nextReq; nextReq -= 2
    c.got.item_stack_response = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
    await sleep(500)
    return (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id)
  }
  const slotOf = (r, container, index) => {
    const g = r && r.containers && r.containers.find(g => g.slot_type.container_id === container)
    return g && g.slots.find(s => s.slot === index)
  }
  const bs = ids.blockSlot
  let r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', bs.slot, bs.item.stack_id), destination: slot('crafting_input', 28, 0) }])
  const grid = slotOf(r, 'crafting_input', 28)
  r = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: fromBlock.network_id, times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('crafting_input', 28, grid ? grid.item_stack_id : 0) },
    { type_id: 'take', legacy_type_id: 0, count: 9, source: slot('creative_output', 50, 0), destination: slot('hotbar', 8, 0) }])
  const made = slotOf(r, 'hotbar', 8)
  const said = await run('/gems count')
  check('a block of ruby crafts into nine rubies in the inventory grid', grid && r && r.status === 'ok' && made && made.count === 9 && said.some(t => t.includes('You hold 16 rubies')),
    short(r) + ' ' + short(said))
  const bad = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: fromBlock.network_id, times_crafted: 1 },
    { type_id: 'take', legacy_type_id: 0, count: 9, source: slot('creative_output', 50, 0), destination: slot('hotbar', 7, 0) }])
  check('and not from an empty grid', bad && bad.status !== 'ok', short(bad))
}

// The gems plugin's smithing and brewing recipes reach Bedrock in the crafting data, with
// its items under their own ids; its loot changes reach a /loot roll.
async function gemSmithBrewLoot(c, run) {
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const rid = n => (reg.find(i => i.name === n) || {}).runtime_id
  const cd = (c.got.crafting_data || [])[0] || {}
  const smith = (cd.smithing_transform_recipes || []).find(r => r.template && r.template.name === 'gems:ruby_upgrade')
  check('the plugin\'s smithing recipe is in the crafting data with its items under their own ids',
    smith && smith.base.name === 'minecraft:diamond_pickaxe' && smith.addition.name === 'gems:ruby' && smith.result.network_id === rid('gems:ruby_pickaxe'), short(smith))
  const awkward = 4, potion = rid('minecraft:potion')
  const brew = (cd.potion_type_recipes || []).find(r => r.ingredient_id === rid('gems:ruby'))
  check('and its brewing recipe: an awkward potion and a ruby make a ruby tonic',
    brew && brew.input_item_id === potion && brew.input_item_meta === awkward && brew.output_item_id === rid('gems:ruby_tonic'), short(brew))
  const strong = (cd.potion_type_recipes || []).filter(r => r.input_item_id === rid('gems:ruby_tonic'))
  check('and the one that brews the tonic further, once: a bottle of a plugin\'s own',
    strong.length === 1 && strong[0].input_item_meta === 0 && strong[0].ingredient_id === rid('minecraft:glowstone_dust') && strong[0].output_item_id === rid('gems:strong_ruby_tonic'), short(strong))
  await run('/clear')
  await run('/loot give BedPlug loot minecraft:chests/buried_treasure', 600)
  const r = await run('/clear BedPlug gems:ruby_block')
  check('a plugin\'s loot change reaches a loot roll for a Bedrock player', r.some(t => t.includes('Removed 1 item')), short(r))
}

// Blocks that turn: StartGame gives the gem cutter a property of its own (flint:facing)
// and a turn for each way, and a Bedrock player who places it gets it facing back at them,
// sent under the network id of that state.
// Plugin models (API 0.16): the gems cog is an entity type of its own, which the pack
// draws, added to the game's list of entity types, with four properties (its pose and
// spin) whose definitions the server sends after StartGame.
// A plugin's machine (API 0.19): a powered gem cutter digs the block in front of it. The
// cracks start once, then their pace is told anew at each step (the client moves them on by
// itself), and stop with the block; what it drops goes into the chest behind it.
async function gemMachine(c, run, eye) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const spot = { x: fx + 2, y: fy, z: fz + 2 }, front = { x: spot.x + 1, y: fy, z: spot.z }
  await run(`/fill ${fx + 1} ${fy} ${fz + 1} ${fx + 3} ${fy + 1} ${fz + 3} minecraft:air`)
  await run(`/setblock ${spot.x} ${fy} ${spot.z} gems:gem_cutter[facing=east]`)
  await run(`/setblock ${spot.x - 1} ${fy} ${spot.z} minecraft:chest`)
  await run(`/setblock ${front.x} ${fy} ${front.z} minecraft:iron_block`)
  await run('/kill @e[type=item]')
  c.got.level_event = []; c.got.update_block = []
  await run(`/setblock ${spot.x} ${fy + 1} ${spot.z} minecraft:redstone_block`, 2200)
  const here = p => Math.floor(p.x) === front.x && Math.floor(p.y) === front.y && Math.floor(p.z) === front.z
  const cracks = (c.got.level_event || []).filter(e => here(e.position) && String(e.event).startsWith('block_')).map(e => [e.event, e.data])
  const names = cracks.map(e => e[0]), paces = cracks.slice(0, -1).map(e => e[1])
  // A bite every four ticks, 65535 being a whole block: together they come to one block.
  const whole = paces.reduce((a, p) => a + p, 0) * 4 / 65535
  check('a machine that digs shows a Bedrock player cracks at its own pace, then none', names[0] === 'block_start_break' && names.slice(-1)[0] === 'block_stop_break' &&
    names.length >= 5 && names.slice(1, -1).every(n => n === 'block_break_speed') && paces.every(p => p > 0) && Math.abs(whole - 1) < 0.15, short(cracks) + ' ' + whole)
  const gone = (c.got.update_block || []).filter(p => here(p.position) && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  const r = await run(`/execute if items block ${spot.x - 1} ${fy} ${spot.z} container.* minecraft:iron_block`)
  check('it breaks the block and puts it into the chest behind it', gone.length >= 1 && gone.slice(-1)[0] === blockHash('minecraft:air') >>> 0 && r.some(t => t.includes('Test passed')), short(gone) + ' ' + short(r))
  await run(`/fill ${fx + 1} ${fy} ${fz + 1} ${fx + 3} ${fy + 1} ${fz + 3} minecraft:air`)
  await run('/kill @e[type=item]')
  // What the player points at: straight down, the ground 1.62 blocks under the eyes.
  for (let i = 0; i < 4; i++) { input(c, eye, { pitch: 90 }); await sleep(50) }
  const look = await run('/gems look')
  check('the plugin sees what a Bedrock player points at', look.some(t => /minecraft:\S+ 1\.6 blocks away, its up side/.test(t)), short(look))
  for (let i = 0; i < 3; i++) { input(c, eye); await sleep(50) }
}

// The gem crusher holds items. A Bedrock game opens a chest screen on a chest only, so this
// player is shown one above the head for as long as the crusher's screen is open.
async function gemCrusher(c, run, reg, eye) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const spot = { x: fx + 2, y: fy, z: fz }, head = { x: fx, y: fy + 2, z: fz }
  const same = (a, b) => a && a.x === b.x && a.y === b.y && a.z === b.z
  const idOf = name => (reg.find(i => i.name === name) || {}).runtime_id
  const air = blockHash('minecraft:air') | 0
  let nextReq = -301
  const request = async (action) => {
    const id = nextReq; nextReq -= 2
    c.got.item_stack_response = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions: [action], custom_names: [], cause: 'chat_public' }] })
    await sleep(300)
    const resp = (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id)
    return resp && resp.status
  }
  await run('/clear')
  await run(`/setblock ${spot.x} ${spot.y} ${spot.z} gems:crusher`)
  for (const k of ['update_block', 'block_entity_data', 'container_open', 'container_close', 'inventory_content', 'inventory_slot']) c.got[k] = []
  await run('/item replace entity BedPlug hotbar.0 with gems:ruby_ore 2')
  const ore = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === idOf('gems:ruby_ore')).pop() || { item: {} }
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: spot, face: 4, hotbar_slot: 0, hand: 'main_hand',
      held_item: ore.item, player_pos: eye, click_pos: { x: 0, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(700)
  const chest = ((c.got.block_entity_data || []).find(p => same(p.position, head)) || { nbt: { value: {} } }).nbt.value
  const open = (c.got.container_open || [])[0] || {}
  const content = (c.got.inventory_content || []).find(p => p.window_id === open.window_id) || { input: [] }
  check('a plugin block that holds items opens on Bedrock as a chest with its name', same(open.coordinates, head) && chest.CustomName && chest.CustomName.value === 'Gem Crusher'
    && content.input.length === 18 && content.input.every(i => i.network_id === 0), short(open) + ' ' + short(chest) + ' ' + content.input.length)
  // The ore goes into the upper row; the third row of the screen is not there.
  const beyond = await request({ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 0, ore.item.stack_id || 0), destination: slot('container', 20, 0) })
  c.got.inventory_slot = []; c.got.update_block = []
  const put = await request({ type_id: 'place', legacy_type_id: 1, count: 2, source: slot('hotbar', 0, ore.item.stack_id || 0), destination: slot('container', 0, 0) })
  await sleep(2600)
  const rubies = (c.got.inventory_slot || []).filter(p => p.window_id === open.window_id && p.slot === 9).pop() || { item: {} }
  check('the ore a Bedrock player puts in is crushed, and a slot it does not have takes nothing', beyond === 'error' && put === 'ok' && rubies.item.network_id === idOf('gems:ruby') && rubies.item.count === 6,
    beyond + ' ' + put + ' ' + short(c.got.inventory_slot))
  const glow = (c.got.update_block || []).filter(p => same(p.position, spot) && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  const states = ['true', 'false'].map(v => blockHashState('gems:crusher', 'flint:lit', v))
  const nbt = ((((c.got.start_game || [])[0] || {}).block_properties || []).find(b => b.name === 'gems:crusher') || {}).state
  check('the crusher is lit while it works and dark again after', short(glow) === short(states) && short(nbt).length > 0 && JSON.stringify(nbt).includes("query.block_state('flint:lit') == 'true'"), short(glow) + ' ' + short(states))
  const took = await request({ type_id: 'place', legacy_type_id: 1, count: 6, source: slot('container', 9, rubies.item.stack_id || 0), destination: slot('hotbar', 3, 0) })
  c.got.update_block = []
  c.queue('container_close', { window_id: open.window_id, window_type: 'container', server: false })
  await sleep(400)
  const back = (c.got.update_block || []).filter(p => same(p.position, head) && p.layer === 0).map(p => p.block_runtime_id)
  const have = await run('/clear BedPlug gems:ruby 0')
  check('its rubies can be taken out, and closing it shows the real block again', took === 'ok' && short(back) === short([air]) && have.some(t => t.includes('6')), took + ' ' + short(back) + ' ' + short(have))
  await run(`/setblock ${spot.x} ${spot.y} ${spot.z} minecraft:air`)
  await run('/clear')
}

// A mob with a shape and movements of its own (API 0.49): an entity type of its own, drawn and
// moved by the pack; the server only says by two properties what it plays and that it walks.
async function gemBeetle(c, run, files, reg) {
  const TYPE = 'gems:mob_ruby_beetle'
  const list = (((((c.got.available_entity_identifiers || [])[0] || {}).nbt || {}).value || {}).idlist || {}).value || {}
  const listed = (list.value || []).find(e => e.id && e.id.value === TYPE)
  const props = (c.got.sync_entity_property || []).map(p => p.nbt.value).find(v => v.type && v.type.value === TYPE)
  const names = props ? props.properties.value.value.map(p => p.name.value + ':' + p.type.value) : []
  const json = f => { try { return JSON.parse(files[f]) } catch (e) { return {} } }
  const desc = (json('entity/flint_mob_gems_ruby_beetle.entity.json')['minecraft:client_entity'] || {}).description || {}
  const geo = (json('models/entity/flint_mob_gems_ruby_beetle.geo.json')['minecraft:geometry'] || [{}])[0]
  const moves = json('animations/flint_mob_gems_ruby_beetle.animation.json').animations || {}
  const ways = json('animation_controllers/flint_mob_gems_ruby_beetle.animation_controllers.json').animation_controllers || {}
  const missing = Object.values(desc.animations || { none: 'none' }).filter(a => !moves[a] && !ways[a])
  check('the pack draws a mob with a shape of its own: its type, its bones, its picture and its movements',
    listed && short(names) === '["flint:plays:0","flint:walks:0"]' && desc.identifier === TYPE && desc.geometry.default === geo.description.identifier &&
    geo.bones.length === 15 && desc.enable_attachables === true && missing.length === 0 && files['textures/entity/flint/mob_gems_ruby_beetle.png'],
    short(listed) + ' ' + short(names) + ' ' + short(desc) + ' ' + short(missing))
  const ints = p => p && p.properties ? p.properties.ints.map(x => x.value) : null
  await run('/kill @e[type=gems:ruby_beetle]')
  c.got.add_entity = []; c.got.set_entity_data = []; c.got.remove_entity = []; c.got.add_item_entity = []
  let r = await run('/gems beetle', 700)
  const id = (r.join(' ').match(/entity (\d+)/) || [])[1]
  const here = (c.got.add_entity || []).filter(p => p.entity_type !== 'minecraft:slime')
  const beetle = here.find(p => String(p.runtime_id) === id)
  check('a Bedrock player sees the beetle as one entity', beetle && beetle.entity_type === TYPE && here.length === 1 && ints(beetle) && ints(beetle)[0] === 0, short(r) + ' ' + short(here.map(p => p.entity_type)) + ' ' + short(ints(beetle)))
  const told = () => (c.got.set_entity_data || []).filter(p => String(p.runtime_entity_id) === id).map(ints).filter(p => p && p.length === 2).map(p => p[0])
  c.got.set_entity_data = []
  r = await run('/gems beetle', 700)
  const first = told().pop()
  c.got.set_entity_data = []
  await run('/gems beetle', 700)
  const again = told().pop()
  await sleep(2600)
  // Two numbers for each movement, taken in turn, or the client would not begin it anew.
  check('its plugin has it flutter, and flutter again', r.some(t => t.includes('spreads its wings')) && first > 0 && again > 0 && first !== again && Math.ceil(first / 2) === Math.ceil(again / 2) && told().pop() === 0,
    short(r) + ' ' + first + ' ' + again + ' ' + short(told()))
  // The client draws what it holds, in its bone `rightItem`.
  c.got.mob_equipment = []
  r = await run('/item replace entity @e[type=gems:ruby_beetle,limit=1] weapon.mainhand with gems:ruby', 500)
  const holds = (c.got.mob_equipment || []).filter(p => String(p.runtime_entity_id) === id).map(p => p.item && p.item.network_id)
  const ruby = (reg.find(i => i.name === 'gems:ruby') || {}).runtime_id
  check('it is told of the ruby the beetle holds', holds.length === 1 && holds[0] === ruby, short(r) + ' ' + short(holds) + ' ' + ruby)
  c.got.set_entity_data = []
  await run('/kill @e[type=gems:ruby_beetle]', 1600)
  const last = told()
  check('it dies by its own movement and is gone', last.some(v => v > 0) && (c.got.remove_entity || []).some(p => String(p.entity_id_self) === id), short(last) + ' ' + short(c.got.remove_entity))
  await run('/kill @e[type=item]')
}

// The properties of a plugin's model (`plugin::models`), sorted by name, as the client numbers them.
const MODEL = ['axis:0', 'glide:1', 'move_x:1', 'move_y:1', 'move_z:1', 'nth:0', 'phase:1', 'pose_x:1', 'pose_y:1', 'skin:0', 'spin:1']
const prop = name => MODEL.findIndex(p => p.startsWith(name + ':'))
const propOf = (p, name) => ([...p.properties.floats, ...p.properties.ints].find(f => f.index === prop(name)) || {}).value

async function gemCog(c, run, files, eye) {
  const list = (((((c.got.available_entity_identifiers || [])[0] || {}).nbt || {}).value || {}).idlist || {}).value || {}
  const ids = (list.value || []).map(e => e.id && e.id.value)
  const cog = (list.value || []).find(e => e.id && e.id.value === 'gems:cog')
  check('the entity list a Bedrock player gets is the game\'s with the cog added', ids.length > 130 && ids.includes('minecraft:pig') && cog && cog.rid.value >= 4096 && cog.summonable.value === 0,
    ids.length + ' ' + short(cog))
  const props = (c.got.sync_entity_property || []).map(p => p.nbt.value).find(v => v.type && v.type.value === 'gems:cog')
  const names = props ? props.properties.value.value.map(p => p.name.value + ':' + p.type.value) : []
  check('the cog\'s properties are defined, sorted by name', JSON.stringify(names) === JSON.stringify(MODEL.map(p => 'flint:' + p)), short(names))
  let entity = {}, geo = {}
  try { entity = JSON.parse(files['entity/flint_gems_cog.entity.json']); geo = JSON.parse(files['models/entity/flint_gems_cog.geo.json']) } catch (e) { console.log('ERR cog pack', e.message) }
  const desc = (entity['minecraft:client_entity'] || {}).description || {}
  const bones = (((geo['minecraft:geometry'] || [])[0] || {}).bones || []).map(b => b.name + ':' + (b.cubes || []).length)
  check('the pack draws the cog: a client entity, its geometry in three bones, its picture and the shared animation',
    desc.identifier === 'gems:cog' && desc.geometry.default === 'geometry.flint.gems_cog' && JSON.stringify(bones) === '["move:0","pose_y:0","pose_x:0","spin:6"]' &&
    files['textures/entity/flint/gems_cog.png'] && files['animations/flint_model.animation.json'], short(desc) + ' ' + short(bones))
  c.got.add_entity = []
  const r = await run('/gems cog', 600)
  const id = ((r.join(' ').match(/entity (\d+)/) || [])[1])
  const added = (c.got.add_entity || []).find(p => String(p.runtime_id) === id)
  const look = added ? ['axis', 'pose_x', 'pose_y', 'spin'].map(n => propOf(added, n)) : []
  // (The phase is where the clock that all models share has a spin of 18 degrees a tick now.)
  const phase = added && propOf(added, 'phase')
  check('/gems cog shows the cog to a Bedrock player as its own entity, standing and spinning by its properties', phase >= 0 && phase < 360 && phase % 18 === 0 &&
    added && added.entity_type === 'gems:cog' && JSON.stringify(look) === '[1,90,90,18]' && Math.abs(added.position.y - Math.round(added.position.y)) < 1e-4 && Math.abs(added.position.x - Math.floor(added.position.x) - 0.5) < 1e-4,
    short(r) + ' ' + short(added && { type: added.entity_type, position: added.position, properties: added.properties }))
  await run('/kill @e[type=item_display]')
}

// Riding (API 0.24): /gems ride seats the player on a cog the plugin moves by the keys its
// rider holds. The keys are read in any seat of anything ridden, a boat too, and none stays
// held for a player who gets off.
async function gemRide(c, run, eye, me) {
  const x = Math.floor(eye.x) + 0.5, z = Math.floor(eye.z) + 0.5
  const hold = async (n, v, flags) => {
    for (let i = 0; i < n; i++) {
      input(c, eye, { move_vector: v, analogue_move_vector: v, raw_move_vector: v, input_data: ['vertical_collision', ...flags] })
      await sleep(50)
    }
  }
  const still = { x: 0, z: 0 }, ahead = { x: 0, z: 1 }
  const nums = r => ((r.find(t => t.includes('entity data')) || '').replace(/§./g, '').match(/-?\d+(\.\d+)?(E-?\d+)?d/g) || []).map(parseFloat)
  const off = async id => { c.queue('interact', { action_id: 'leave_vehicle', target_entity_id: id, has_position: false }); await sleep(400) }
  const linked = id => (c.got.set_entity_link || []).some(p => BigInt(p.link.ridden_entity_id) === id && BigInt(p.link.rider_entity_id) === me && p.link.type !== 0)

  c.got.set_entity_link = []
  let r = await run('/gems ride', 600)
  const id = BigInt((r.join(' ').match(/entity (\d+)/) || [0, 0])[1])
  check('/gems ride seats a Bedrock player on a cog', id > 0n && linked(id), short(r) + ' ' + short(c.got.set_entity_link))
  const cog = '@e[type=item_display,sort=nearest,limit=1]'
  await hold(3, still, [])
  const a = nums(await run(`/data get entity ${cog} Pos`))
  await hold(20, ahead, ['up', 'jump_down', 'sprint_down'])
  r = await run('/gems keys')
  check('the plugin reads the keys a Bedrock rider holds', r.some(t => t.includes('Keys: forward jump sprint')), short(r))
  await hold(20, ahead, ['up', 'jump_down'])
  await hold(3, still, [])
  const b = nums(await run(`/data get entity ${cog} Pos`))
  const p = nums(await run('/data get entity BedPlug Pos'))
  const moved = Math.hypot(b[0] - a[0], b[2] - a[2])
  check('and moves the cog by them, its rider along', moved > 2 && b[1] > a[1] + 2 && Math.hypot(p[0] - b[0], p[2] - b[2]) < 0.01 && Math.abs(p[1] - b[1]) < 1, short([a, b, p]))
  await hold(3, ahead, ['up'])
  await off(id)
  r = await run('/gems keys')
  const gone = await run(`/execute unless entity ${cog}`)
  check('getting off with a key held leaves none held, and the cog goes', r.some(t => t.includes('Keys: none')) && gone.some(t => t.includes('Test passed')), short(r) + ' ' + short(gone))

  // A boat, from its first seat and from the one behind.
  for (const [seat, first] of [['the first seat', false], ['the second seat', true]]) {
    await run(`/tp BedPlug ${x} ~ ${z}`)
    c.got.add_entity = []
    await run(`/summon minecraft:oak_boat ${x} ~2 ${z} {Tags:["keys"],NoGravity:1b}`, 500)
    const boat = (c.got.add_entity || []).find(p => p.entity_type === 'minecraft:boat')
    if (first) await run(`/summon minecraft:pig ${x} ~2 ${z} {Tags:["keys","pilot"],NoAI:1b}`)
    if (first) await run('/ride @e[tag=pilot,limit=1] mount @e[type=oak_boat,tag=keys,limit=1]')
    await run('/ride BedPlug mount @e[type=oak_boat,tag=keys,limit=1]', 500)
    await hold(3, ahead, ['up'])
    const on = await run('/gems keys')
    if (boat) await off(BigInt(boat.runtime_id))
    const after = await run('/gems keys')
    check(`in a boat, in ${seat}, the keys are read too, and none after getting off`, on.some(t => t.includes('Keys: forward')) && after.some(t => t.includes('Keys: none')), short(on) + ' ' + short(after))
    await run('/kill @e[tag=keys]')
  }
}

// Holding a player still (API 0.56): /gems steer has them steer a cog from where they stand.
// Their game is told to leave the walking keys and the jump key alone (by the numbers Mojang's
// server uses for them), and still says how the stick is held, by which the cog moves.
async function gemSteer(c, run, eye) {
  const nums = r => ((r.find(t => t.includes('entity data')) || '').replace(/§./g, '').match(/-?\d+(\.\d+)?(E-?\d+)?d/g) || []).map(parseFloat)
  const locks = () => (c.got.update_client_input_locks || []).map(p => Number(typeof p.locks === 'object' ? p.locks._value : p.locks))
  const speeds = () => { const l = ((c.got.update_abilities || []).pop() || {}).abilities; return l && l[0] ? [l[0].fly_speed, l[0].vertical_fly_speed].map(v => Math.round(v * 100) / 100) : l }
  const hold = async (n, raw, flags) => {
    // (What a held game sends: the stick moves nothing, and is told as it is at the end.)
    for (let i = 0; i < n; i++) { input(c, eye, { raw_move_vector: raw, input_data: ['vertical_collision', ...flags] }); await sleep(50) }
  }
  const cog = '@e[type=item_display,sort=nearest,limit=1]'
  await run('/kill @e[type=item_display]')
  c.got.update_client_input_locks = []; c.got.update_abilities = []
  let r = await run('/gems steer', 600)
  check('/gems steer holds a Bedrock player still', short(locks()) === '[80]' && short(speeds()) === '[0,0]' && r.some(t => t.includes('You steer a cog')), short(r) + ' ' + short(locks()) + ' ' + short(speeds()))
  await hold(3, { x: 0, z: 0 }, [])
  const a = nums(await run(`/data get entity ${cog} Pos`))
  await hold(10, { x: 0, z: 1 }, ['jump_current_raw'])
  r = await run('/gems keys')
  await hold(10, { x: 0, z: 1 }, ['jump_current_raw'])
  await hold(3, { x: 0, z: 0 }, [])
  const b = nums(await run(`/data get entity ${cog} Pos`))
  check('and their keys move the cog', r.some(t => t.includes('Keys: forward jump')) && Math.hypot(b[0] - a[0], b[2] - a[2]) > 2 && b[1] > a[1] + 2, short(r) + ' ' + short([a, b]))
  c.got.update_client_input_locks = []; c.got.update_abilities = []
  r = await run('/gems steer', 600)
  const gone = await run(`/execute unless entity ${cog}`)
  check('once more lets them go, and the cog goes', short(locks()) === '[0]' && short(speeds()) === '[0.05,1]' && gone.some(t => t.includes('Test passed')), short(r) + ' ' + short(locks()) + ' ' + short(speeds()) + ' ' + short(gone))
}

// Slimes come up in a flat world, and strike whoever is not creative: take them away (one that is
// killed leaves small ones; peace takes them all), and have no more of them come.
async function noSlimes(run) {
  await run('/gamerule spawn_mobs false')
  const was = (await run('/difficulty')).join(' ').replace(/§./g, '').match(/(peaceful|easy|normal|hard)\b/i)
  await run('/difficulty peaceful', 400)
  await run('/difficulty ' + (was ? was[1].toLowerCase() : 'easy'))
}

// A shield of the plugin's own (API 0.56): the pack draws the game's shield with its picture on
// the arm, and it stops a zombie's blow from ahead while the player sneaks, as vanilla's does.
async function gemShield(c, run, eye, files) {
  let att = {}
  try { att = JSON.parse(files['attachables/flint_gems_ruby_shield.json'])['minecraft:attachable'].description } catch (e) {}
  const look = (att.textures || {}).default
  check('the pack draws the ruby shield as the game does its own, with its picture', att.identifier === 'gems:ruby_shield' && (att.geometry || {}).default === 'geometry.shield' && files[`${look}.png`], short(att))
  const x = Math.floor(eye.x) + 0.5, z = Math.floor(eye.z) + 0.5, foe = '@e[type=zombie,tag=foe,limit=1]'
  const plain = r => r.join(' ').replace(/§./g, '')
  await noSlimes(run)
  await run('/clear'); await run('/gamemode survival BedPlug')
  await run(`/tp BedPlug ${x} ~ ${z} 0 0`, 400)
  await run(`/summon minecraft:zombie ${x} ~ ${z + 2} {NoAI:1b,Tags:["foe"],equipment:{head:{id:"minecraft:stone_button"}}}`)
  await run('/item replace entity BedPlug weapon.offhand with gems:ruby_shield', 400)
  await sleep(3000)
  const at = extra => Object.assign({ pitch: 0, yaw: 0, head_yaw: 0 }, extra)
  const struck = async () => {
    await run('/effect give BedPlug minecraft:instant_health 1 10 true', 600)
    await run(`/damage BedPlug 6 minecraft:mob_attack by ${foe}`, 300)
    return parseFloat((plain(await run('/data get entity BedPlug Health')).match(/(-?[\d.]+)f/) || [])[1])
  }
  input(c, eye, at()); await sleep(50)
  const before = await struck()
  for (let i = 0; i < 12; i++) { input(c, eye, at({ input_data: ['vertical_collision', 'sneaking', 'sneak_down'] })); await sleep(50) }
  const after = await struck()
  const fire = plain(await run(`/data get entity ${foe} Fire`))
  const worn = plain(await run('/data get entity BedPlug equipment.offhand.components."minecraft:damage"'))
  check('it stops a blow while a Bedrock player sneaks, and the zombie burns for it', before < 20 && after === 20 && /: [1-9]\d*s/.test(fire) && /: [1-9]\d*/.test(worn), short([before, after, fire, worn]))
  input(c, eye, at()); await sleep(100)
  await run('/kill ' + foe); await run('/clear'); await run('/effect clear BedPlug'); await run('/gamemode creative BedPlug')
  await run('/gamerule spawn_mobs false')
}

// Blocks light goes through (API 0.17). The grate is drawn with the holes of its picture;
// the drive shaft is not drawn (a picture of nothing on all sides), but its item and the
// bits that fly when it breaks have its picture, and a rod turns in its place.
async function gemOpen(c, run, eye, defs, reg, files, rid) {
  const at = (v, path) => path.split('/').reduce((v, k) => { v = v && v.value !== undefined ? v.value : v; return v && v[k] }, v)
  const val = (n, path) => { const d = defs.find(b => b.name === n), v = d && at(d.state.value.components, path); return v && v.value !== undefined ? v.value : v }
  const grate = 'gems:ruby_grate', shaft = 'gems:drive_shaft', ore = 'gems:ruby_ore'
  const face = n => ['texture', 'render_method'].map(k => val(n, `minecraft:material_instances/materials/*/${k}`))
  const damp = [grate, shaft, ore].map(n => val(n, 'minecraft:light_dampening/lightLevel'))
  const wire = [grate, shaft, ore].map(n => val(n, 'minecraft:redstone_conductivity/redstoneConductor'))
  check('see-through blocks let light through and no redstone, a solid one the other way round', JSON.stringify([damp, wire]) === '[[1,0,15],[0,0,1]]', short([damp, wire]))
  let terrain = {}
  try { terrain = JSON.parse(files['textures/terrain_texture.json']).texture_data } catch (e) { console.log('ERR terrain', e.message) }
  const none = terrain.flint_unseen && files[`${terrain.flint_unseen.textures}.png`]
  check('the grate is drawn with its picture\'s holes, the drive shaft with a picture of nothing', JSON.stringify([face(grate), face(shaft), face(ore)]) ===
    '[["flint_gems_ruby_grate","alpha_test_single_sided"],["flint_unseen","alpha_test_single_sided"],["flint_gems_ruby_ore","opaque"]]' && none, short([face(grate), face(shaft), face(ore)]) + ' ' + !!none)
  const look = [val(shaft, 'minecraft:item_visual/geometryDescription/identifier'), val(shaft, 'minecraft:item_visual/materialInstancesDescription/materials/iron/texture'),
    val(shaft, 'minecraft:destruction_particles/texture'), val(shaft, 'minecraft:geometry/identifier')]
  check('the drive shaft\'s item has its model, its bits its own picture', JSON.stringify(look) === '["geometry.flint_gems_shaft","flint_gems_shaft.iron","flint_gems_drive_shaft","minecraft:geometry.full_block"]' &&
    val(grate, 'minecraft:item_visual') === undefined, short(look))

  const item = reg.find(i => i.name === shaft)
  await run('/clear')
  c.got.inventory_slot = []
  await run('/give BedPlug gems:drive_shaft 4', 600)
  const slot = item && (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === item.runtime_id).pop()
  if (!slot) { check('the drive shaft is given', false, short(c.got.inventory_slot)); return }
  c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const base = { x: fx + 2, y: fy, z: fz }, spot = { x: fx + 1, y: fy, z: fz }
  await run(`/setblock ${base.x} ${base.y} ${base.z} minecraft:stone`)
  await run(`/setblock ${base.x} ${fy} ${fz + 2} ${grate}`)
  c.got.update_block = []; c.got.add_entity = []; c.got.set_entity_data = []; c.got.remove_entity = []
  // Against the west face of the stone: it lies east to west, and its rod with it.
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: base, face: 4, hotbar_slot: slot.slot, hand: 'main_hand',
      held_item: slot.item, player_pos: eye, click_pos: { x: 0, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(700)
  const sent = (c.got.update_block || []).filter(p => p.position.x === spot.x && p.position.y === spot.y && p.position.z === spot.z && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  const want = blockHashState(shaft, 'flint:axis', 'x')
  const r = await run(`/execute if block ${spot.x} ${spot.y} ${spot.z} gems:drive_shaft[axis=x]`)
  check('a placed drive shaft lies along the face it is put against, under its own id', sent.length >= 1 && sent.every(h => h === want) && r.some(t => t.includes('Test passed')), short(sent) + ' want ' + want + ' ' + short(r))
  const rod = (c.got.add_entity || []).find(p => p.entity_type === 'gems:shaft')
  const spins = (c.got.set_entity_data || []).filter(p => rod && p.runtime_entity_id === rod.runtime_id).map(p => propOf(p, 'spin')).filter(v => v !== undefined)
  const spin = rod && [propOf(rod, 'spin'), ...spins].pop()
  check('and a rod turns in its place', rod && Math.abs(rod.position.x - (spot.x + 0.5)) < 1e-4 && Math.abs(rod.position.y - spot.y) < 1e-4 && Math.abs(rod.position.z - (spot.z + 0.5)) < 1e-4 && spin === 6,
    short(rod && { position: rod.position, properties: rod.properties }) + ' ' + short(spins))
  await run('/gamemode creative')
  c.got.remove_entity = []
  input(c, eye, { block_action: [{ action: 'start_break', position: spot, face: 1 }] })
  await sleep(700)
  const broken = await run(`/execute if block ${spot.x} ${spot.y} ${spot.z} minecraft:air`)
  check('breaking the drive shaft takes its rod away', broken.some(t => t.includes('Test passed')) && rod && (c.got.remove_entity || []).some(p => p.entity_id_self === rod.unique_id), short(broken) + ' ' + short(c.got.remove_entity))
  await run(`/setblock ${base.x} ${base.y} ${base.z} minecraft:air`)
  await run(`/setblock ${base.x} ${fy} ${fz + 2} minecraft:air`)
  await run(`/setblock ${spot.x} ${spot.y} ${spot.z} minecraft:air`)
  await run('/kill @e[type=item_display]')
  await run('/clear')
}

// Plugin blocks in water (API 0.22): to a Bedrock game that is the same block with water as a
// second block in its place. And what the plugin does with water.
async function gemWater(c, run, eye, defs) {
  const rules = n => { const d = defs.find(b => b.name === `gems:${n}`); return d && JSON.stringify((d.state.value.components.value['minecraft:liquid_detection'] || {}).value) }
  const wets = ['ruby_grate', 'ruby_rod', 'pedestal'].map(rules), others = ['ruby_ore', 'drive_shaft', 'crusher'].map(rules)
  check('the block list says which blocks water can stand in', wets.every(r => r && r.includes('canContainLiquid') && r.includes('"water"')) && others.every(r => r === undefined), short(wets) + ' ' + short(others))
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const spot = { x: fx + 2, y: fy, z: fz }
  const layer = n => (c.got.update_block || []).filter(p => p.position.x === spot.x && p.position.y === spot.y && p.position.z === spot.z && p.layer === n).map(p => p.block_runtime_id >>> 0)
  const set = async block => { c.got.update_block = []; await run(`/setblock ${spot.x} ${spot.y} ${spot.z} ${block}`); return [layer(0), layer(1)] }
  await run(`/setblock ${spot.x} ${spot.y} ${spot.z} minecraft:air`)
  const dry = await set('gems:ruby_grate'), wet = await set('gems:ruby_grate[waterlogged=true]'), gone = await set('minecraft:air')
  const own = blockHash('gems:ruby_grate') >>> 0, air = blockHash('minecraft:air') >>> 0
  const water = [...new Set(wet[1])]
  check('a block in water is the same block with water in the second layer', dry[0].length >= 1 && dry[0].every(h => h === own) && dry[1].every(h => h === air) &&
    wet[0].every(h => h === own) && water.length === 1 && water[0] !== air && gone[1].slice(-1)[0] === air, short([dry, wet, gone]))
  // The player stands in the open: dry, then in a source that the plugin reads.
  const before = await run('/gems water')
  await run(`/setblock ${fx} ${fy} ${fz} minecraft:water`)
  const inside = await run('/gems water')
  await run(`/fill ${fx - 9} ${fy} ${fz - 9} ${fx + 9} ${fy} ${fz + 9} minecraft:air replace minecraft:water`)
  await run(`/fill ${fx - 9} ${fy} ${fz - 9} ${fx + 9} ${fy} ${fz + 9} minecraft:air replace minecraft:water`)
  check('the plugin reads the water a Bedrock player stands in', before.some(t => t.includes('dry ground')) && inside.some(t => t.includes('minecraft:water, 0.89 high') && t.includes('a source')), short(before) + ' ' + short(inside))
}

// A plugin fills blocks that hold items without being chests: food on a campfire reaches a
// Bedrock player in the block's own data, and a disc in a jukebox plays.
async function gemHolders(c, run, eye) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const spot = [fx + 2, fy, fz].join(' ')
  const data = () => (c.got.block_entity_data || []).filter(p => p.position.x === fx + 2 && p.position.y === fy && p.position.z === fz).map(p => JSON.stringify(p.nbt))
  await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5} -90 37`, 500)
  await run(`/setblock ${spot} minecraft:campfire`)
  await run('/item replace entity BedPlug weapon.mainhand with minecraft:beef 2')
  c.got.block_entity_data = []
  const put = await run('/gems serve'), shown = data()
  c.got.block_entity_data = []
  const took = await run('/gems take'), after = data()
  check('food a plugin puts on a campfire is shown there until it takes it off', put.some(t => t.includes('Put 2 minecraft:beef')) && shown.some(d => d.includes('minecraft:beef')) &&
    took.some(t => t.includes('Took 2 minecraft:beef')) && after.length > 0 && !after[after.length - 1].includes('minecraft:beef'), short([put, shown, took, after]))
  await run(`/setblock ${spot} minecraft:jukebox`)
  await run('/item replace entity BedPlug weapon.mainhand with minecraft:music_disc_cat')
  c.got.play_sound = []; c.got.clientbound_update_sound_data = []
  const stopped = () => (c.got.clientbound_update_sound_data || []).length
  await run('/gems serve')
  const heard = (c.got.play_sound || []).map(p => p.name).filter(n => n.startsWith('record.')), early = stopped()
  await run('/gems take')
  check('a disc a plugin puts into a jukebox plays until it takes it out', short(heard) === short(['record.cat']) && early === 0 && stopped() === 1, short([heard, early, stopped()]))
  await run(`/setblock ${spot} minecraft:air`)
  await run('/clear')
}

// The wind rose (API 0.35): a picture for each side, and two properties of its own.
async function gemRose(c, run, defs, files, eye) {
  const def = defs.find(b => b.name === 'gems:wind_rose'), text = JSON.stringify(def || {})
  const face = (side, end) => text.includes(`"${side}":{"type":"compound","value":{`) && text.includes(`"flint_gems_wind_rose${end}"`) && files[`textures/blocks/gems/wind_rose${end}.png`]
  check('a Bedrock player gets a picture for each side of a block', [['north', '_front'], ['south', '_back'], ['east', '_left'], ['west', '_right'], ['up', '-0_top'], ['up', '-3_top']].every(([s, e]) => face(s, e)), text.slice(0, 1500))
  check('and what looks different for each way its properties go together', text.includes("query.block_state('flint:points') == 'west' && query.block_state('flint:lit') == 'true'"), text.slice(-1500))
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const at = { x: fx + 2, y: fy, z: fz }
  await run('/clear')
  await run(`/setblock ${at.x} ${at.y} ${at.z} gems:wind_rose`)
  const seen = []
  for (const side of [4, 1, 3]) {
    c.got.update_block = []
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: at, face: side, hotbar_slot: 0, hand: 'main_hand',
        held_item: { network_id: 0 }, player_pos: eye, click_pos: { x: 0.5, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(400)
    seen.push(...(c.got.update_block || []).filter(p => p.position.x === at.x && p.position.y === at.y && p.position.z === at.z && p.layer === 0).map(p => p.block_runtime_id >>> 0).slice(-1))
  }
  const want = [['west', 'false'], ['west', 'true'], ['south', 'true']].map(([points, lit]) => blockHashStates('gems:wind_rose', { 'flint:points': points, 'flint:lit': lit }))
  check('a click turns its arrow, another lights it, each by itself', short(seen) === short(want), short(seen) + ' ' + short(want))
  await run(`/setblock ${at.x} ${at.y} ${at.z} minecraft:air`)
}

// Plants of a plugin's own (API 0.41): their items are items of their own with a flat picture,
// that put a block down, as Mojang's red shrub is; their blocks are two pictures that cross.
async function gemPlants(c, run, reg, defs, files, eye, rid) {
  const full = v => JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)
  const items = ['gems:ruby_rose', 'gems:ruby_wheat'].map(n => reg.find(i => i.name === n))
  if (items.some(i => !i)) { check('the plants are in the item list', false, short(items)); return }
  const told = items.map(i => full(i.nbt))
  check('a plant\'s item is one of its own that puts its block down', items.every(i => i.runtime_id > 0 && i.component_based) &&
    told.every((t, k) => t.includes(`"minecraft:block_placer":{"type":"compound","value":{`) && t.includes(`"block":{"type":"string","value":"${items[k].name}"}`) && t.includes('"replaceBlockItem":{"type":"byte","value":1}') && t.includes('"minecraft:icon"')) &&
    files['textures/items/gems/ruby_rose.png'] && files['textures/items/gems/ruby_wheat.png'], items.map(i => i.runtime_id) + ' ' + told[0].slice(0, 1500))
  const looks = ['gems:ruby_rose', 'gems:ruby_wheat'].map(n => full(defs.find(b => b.name === n) || {}))
  check('and its block two pictures that cross, to walk through', looks.every(t => t.includes('minecraft:geometry.cross') && t.includes('alpha_test_single_sided') && /"minecraft:collision_box":\{"type":"compound","value":\{[^]*?"enabled":\{"type":"byte","value":0\}/.test(t)) &&
    ['', '-1', '-2'].every(end => looks[1].includes(`"flint_gems_ruby_wheat${end}"`) && files[`textures/blocks/gems/ruby_wheat${end}.png`]), looks[1].slice(0, 1800))

  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const rose = { x: fx + 2, y: fy, z: fz }, crop = { x: fx + 2, y: fy, z: fz + 1 }
  const under = q => `${q.x} ${q.y - 1} ${q.z}`, there = q => `${q.x} ${q.y} ${q.z}`
  const updates = q => (c.got.update_block || []).filter(p => p.position.x === q.x && p.position.y === q.y && p.position.z === q.z && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  const is = async (q, block) => (await run(`/execute if block ${there(q)} ${block}`)).some(t => t.includes('Test passed'))
  await run('/gamemode creative'); await run('/clear')
  for (const q of [rose, crop]) { await run(`/setblock ${there(q)} minecraft:air`); await run(`/setblock ${under(q)} minecraft:grass_block`) }
  const hold = async (name, id) => {
    await run('/clear')
    c.got.inventory_slot = []
    await run(`/give BedPlug ${name} 16`, 500)
    const slot = (c.got.inventory_slot || []).filter(p => p.item && (id ? p.item.network_id === id : p.item.network_id !== 0)).pop()
    if (slot) c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
    await sleep(200)
    return slot
  }
  const click = async (slot, on) => {
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: on, face: 1, hotbar_slot: slot.slot, hand: 'main_hand',
        held_item: slot.item, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(400)
  }
  const below = q => ({ x: q.x, y: q.y - 1, z: q.z })
  const age = k => blockHashState('gems:ruby_wheat', 'flint:age', String(k))
  const flower = await hold('gems:ruby_rose', items[0].runtime_id)
  if (!flower) { check('the ruby rose is given', false, short(c.got.inventory_slot)); return }
  c.got.update_block = []
  await click(flower, below(rose))
  const placed = updates(rose), own = blockHash('gems:ruby_rose') >>> 0
  check('a plant is put on the ground under its own id, by an item that names no block', placed.length >= 1 && placed.every(h => h === own) && flower.item.block_runtime_id === 0 && await is(rose, 'gems:ruby_rose'), short(placed) + ' want ' + own + ' ' + short(flower.item))
  // Two blocks high (API 0.69): bone meal makes the rose a bush, and the bush drop another one.
  // Its item puts both halves there, and they go together.
  const bush = reg.find(i => i.name === 'gems:ruby_rose_bush'), top = { x: rose.x, y: rose.y + 1, z: rose.z }
  const tall = full(defs.find(b => b.name === 'gems:ruby_rose_bush') || {})
  check('a tall plant has a picture for each half, and its item that of the upper one', bush && tall.includes("query.block_state('flint:half') == 'upper'") && tall.includes('minecraft:geometry.cross') &&
    ['ruby_rose_bush', 'ruby_rose_bush_top'].every(n => tall.includes(`"flint_gems_${n}"`) && files[`textures/blocks/gems/${n}.png`]) &&
    files['textures/items/gems/ruby_rose_bush.png'] && Buffer.compare(files['textures/items/gems/ruby_rose_bush.png'], files['textures/blocks/gems/ruby_rose_bush_top.png']) === 0, tall.slice(0, 2500))
  const halves = ['lower', 'upper'].map(half => blockHashState('gems:ruby_rose_bush', 'flint:half', half))
  const last = () => [rose, top].map(q => updates(q).pop())
  const loose = () => (c.got.add_item_entity || []).map(p => p.item.network_id)
  const food = await hold('minecraft:bone_meal')
  c.got.update_block = []; c.got.add_item_entity = []
  if (food) await click(food, rose)
  const became = last(), early = loose()
  if (food) await click(food, top)
  check('bone meal makes the rose a bush of two halves, and then the bush drop another', short(became) === short(halves) && early.length === 0 && short(loose()) === short([bush.runtime_id]),
    short(became) + ' want ' + short(halves) + ' ' + short(early) + ' ' + short(loose()))
  c.got.update_block = []
  await run(`/setblock ${there(rose)} minecraft:air`)
  const cut = last(), stem = await hold('gems:ruby_rose_bush', bush.runtime_id)
  c.got.update_block = []
  if (stem) await click(stem, below(rose))
  check('its halves go together, and its item puts both there', cut.every(h => h !== halves[0] && h !== halves[1]) && short(last()) === short(halves), short(cut) + ' ' + short(last()) + ' want ' + short(halves))
  await run(`/setblock ${there(rose)} minecraft:air`); await run('/kill @e[type=item]')
  const seeds = await hold('gems:ruby_wheat', items[1].runtime_id)
  if (!seeds) { check('the ruby seeds are given', false, short(c.got.inventory_slot)); return }
  await click(seeds, below(crop))
  const grass = await is(crop, 'minecraft:air')
  await run(`/setblock ${under(crop)} minecraft:farmland[moisture=7]`)
  c.got.update_block = []
  await click(seeds, below(crop))
  const sown = updates(crop)
  check('its seeds go on farmland and not on grass', grass && sown.length >= 1 && sown[sown.length - 1] === age(0), grass + ' ' + short(sown) + ' want ' + age(0))
  const meal = await hold('minecraft:bone_meal')
  c.got.update_block = []
  if (meal) for (let i = 0; i < 4; i++) await click(meal, crop)
  const grew = updates(crop)
  check('bone meal ripens it', grew.length >= 1 && grew[grew.length - 1] === age(2) && await is(crop, 'gems:ruby_wheat[age=2]'), short(grew) + ' want ' + age(2))
  await run('/clear'); await run('/kill @e[type=item]'); await run('/gamemode survival')
  c.got.add_item_entity = []
  input(c, eye, { block_action: [{ action: 'start_break', position: crop, face: 1 }] })
  await sleep(100)
  input(c, eye, { block_action: [{ action: 'predict_break', position: crop, face: 1 }] })
  await sleep(500)
  const ruby = reg.find(i => i.name === 'gems:ruby'), got = (c.got.add_item_entity || []).map(p => p.item.network_id)
  check('a ripe one gives rubies and seeds, at a touch', await is(crop, 'minecraft:air') && ruby && got.length === 2 && got.includes(ruby.runtime_id) && got.includes(items[1].runtime_id), short(got) + ' want ' + ruby.runtime_id + ' ' + items[1].runtime_id)
  await run('/gamemode creative'); await run('/kill @e[type=item]'); await run('/clear')
  for (const q of [rose, crop]) { await run(`/setblock ${there(q)} minecraft:air`); await run(`/setblock ${under(q)} minecraft:grass_block`) }
}

// Trees of a plugin's own (API 0.68): the leaves are blocks a hoe cuts, the sapling is a plant, and
// bone meal makes it a tree whose blocks the player is sent under their own ids.
async function gemTrees(c, run, reg, defs, files, eye, rid) {
  const full = v => JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)
  const [log, leaves, sapling] = ['log', 'leaves', 'sapling'].map(n => full(defs.find(b => b.name === 'gems:ruby_' + n) || {}))
  check('ruby logs, leaves and saplings are blocks of the plugin\'s', log.includes('minecraft:is_axe_item_destructible') && leaves.includes('minecraft:is_hoe_item_destructible') && leaves.includes('alpha_test') &&
    sapling.includes('minecraft:geometry.cross') && ['log', 'log_top', 'leaves', 'sapling'].every(n => files[`textures/blocks/gems/ruby_${n}.png`]), leaves.slice(0, 1500))
  const at = { x: Math.floor(eye.x) + 2, y: Math.round(eye.y - 1.62), z: Math.floor(eye.z) }
  const box = `${at.x - 3} ${at.y} ${at.z - 3} ${at.x + 3} ${at.y + 9} ${at.z + 3}`
  const is = async (y, block) => (await run(`/execute if block ${at.x} ${at.y + y} ${at.z} ${block}`)).some(t => t.includes('Test passed'))
  const click = async (slot, on, y) => {
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: on, face: 1, hotbar_slot: slot.slot, hand: 'main_hand',
        held_item: slot.item, player_pos: eye, click_pos: { x: 0.5, y, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(250)
  }
  const hold = async name => {
    await run('/clear')
    c.got.inventory_slot = []
    await run(`/give BedPlug ${name} 64`, 500)
    const slot = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id !== 0).pop()
    if (slot) c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
    await sleep(200)
    return slot
  }
  await run('/gamemode creative')
  await run(`/setblock ${at.x} ${at.y - 1} ${at.z} minecraft:grass_block`)
  const seed = await hold('gems:ruby_sapling')
  c.got.update_block = []
  if (seed) await click(seed, { x: at.x, y: at.y - 1, z: at.z }, 1)
  const planted = (c.got.update_block || []).filter(p => p.position.x === at.x && p.position.y === at.y && p.position.z === at.z && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  check('a ruby sapling is planted', planted.length >= 1 && planted.every(h => h === (blockHash('gems:ruby_sapling') >>> 0)) && await is(0, 'gems:ruby_sapling'), short(planted))
  const meal = await hold('minecraft:bone_meal')
  c.got.update_block = []; c.got.update_subchunk_blocks = []
  let used = 0
  while (meal && used < 40 && await is(0, 'gems:ruby_sapling')) { await click(meal, at, 0.5); used++ }
  await sleep(300)
  const sent = [...(c.got.update_block || []).filter(p => p.layer === 0).map(p => ({ at: p.position, id: p.block_runtime_id >>> 0 })),
    ...(c.got.update_subchunk_blocks || []).flatMap(p => p.blocks.map(b => ({ at: b.position, id: b.runtime_id >>> 0 })))]
  const count = id => new Set(sent.filter(s => s.id === (id >>> 0) && Math.abs(s.at.x - at.x) <= 3 && Math.abs(s.at.z - at.z) <= 3).map(s => short(s.at))).size
  const trunk = count(blockHashState('gems:ruby_log', 'flint:axis', 'y')), crown = count(blockHashState('gems:ruby_leaves', 'flint:persistent', 'false'))
  check('bone meal makes it a tree of ruby logs and leaves', await is(0, 'gems:ruby_log[axis=y]') && await is(3, 'gems:ruby_log[axis=y]') && trunk >= 4 && trunk <= 6 && crown >= 20, `${used} ${trunk} ${crown} ${short(sent.slice(0, 5))}`)
  await run(`/fill ${box} minecraft:air`); await run('/kill @e[type=item]'); await run('/clear')
}

// What the items are good for (API 0.70): the item list says what burns, goes into a composter,
// is rare or leaves a bottle; the crown's lines come with it; and the ruby log, which burns, is an
// item of its own that places the log and looks like it.
async function gemTraits(c, run, reg) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const of = n => { const i = reg.find(i => i.name === `gems:${n}`); return i ? { id: i.runtime_id, based: i.component_based, comps: (plain(i.nbt) || {}).components || {} } : { comps: {} } }
  const [crown, log, leaves, sapling, tonic, block] = ['ruby_crown', 'ruby_log', 'ruby_leaves', 'ruby_sapling', 'ruby_tonic', 'ruby_block'].map(of)
  const value = (i, name) => (i.comps[`minecraft:${name}`] || {})
  check('the crown has a rare name and fire does not harm it', value(crown, 'rarity').value === 'epic' && value(crown, 'fire_resistant').value === 1, short(crown.comps))
  check('ruby logs and saplings burn, leaves and saplings go into a composter', value(log, 'fuel').duration === 15 && value(sapling, 'fuel').duration === 5 &&
    value(leaves, 'compostable').composting_chance === 30 && value(sapling, 'compostable').composting_chance === 30, short([value(log, 'fuel'), value(sapling, 'fuel'), value(leaves, 'compostable')]))
  const placer = value(log, 'block_placer')
  check('a block that burns has an item of its own that looks like the block', log.id > 0 && placer.block === 'gems:ruby_log' && placer.replaceBlockItem === 1 && placer.canUseBlockAsIcon === 1 &&
    !(log.comps.item_properties || {})['minecraft:icon'] && block.id < 0 && !block.comps['minecraft:block_placer'], short(log.comps))
  check('the tonic leaves a bottle', (value(tonic, 'food').using_converts_to || {}).name === 'minecraft:glass_bottle', short(value(tonic, 'food')))
  await run('/clear')
  c.got.inventory_slot = []
  await run('/give BedPlug gems:ruby_crown', 500)
  const slot = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === crown.id).pop()
  const lines = plain(((((slot || {}).item || {}).extra || {}).nbt || {}).nbt || {})
  check('the crown comes with its two lines', short((lines.display || {}).Lore) === short(['§r§7Fit for a king of the hill.', '§r§7§cOpen at the top: no shade.']), short(lines))
  await run('/clear')
}

// The ruby bow (API 0.34): the item list says it is held like a bow, and letting go of it
// shoots an arrow, wears it and starts its cooldown, which the game knows by the item's id.
async function gemBow(c, run, reg, files, eye, use, rid) {
  const full = v => JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)
  const bow = reg.find(i => i.name === 'gems:ruby_bow')
  if (!bow) { check('the ruby bow is in the item list', false, ''); return }
  const bc = full(bow.nbt)
  check('the ruby bow is held like a bow, wears down and rests by itself', /"minecraft:use_animation":\{"type":"compound","value":\{"value":\{"type":"string","value":"bow"\}/.test(bc) &&
    /"use_duration":\{"type":"int","value":72000\}/.test(bc) && /"use_animation":\{"type":"int","value":4\}/.test(bc) && /"category":\{"type":"string","value":"gems:ruby_bow"\}/.test(bc) &&
    /"max_durability":\{"type":"int","value":500\}/.test(bc) && !bc.includes('"minecraft:food"') && files['textures/items/gems/ruby_bow.png'], bc.slice(0, 1800))
  await run('/clear')
  await run('/gamemode survival BedPlug')
  c.got.inventory_slot = []
  await run('/give BedPlug gems:ruby_bow', 700)
  const slot = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === bow.runtime_id).pop()
  if (!slot) { check('the ruby bow is given', false, short(c.got.inventory_slot)); return }
  c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
  await sleep(200)
  const letGo = () => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_release', actions: [],
    transaction_data: { action_type: 'release', hotbar_slot: slot.slot, held_item: slot.item, head_pos: eye, hand: 'main_hand' } } })
  const arrows = () => (c.got.add_entity || []).filter(p => p.entity_type === 'minecraft:arrow')
  for (const k of ['add_entity', 'client_start_item_cooldown', 'inventory_slot']) c.got[k] = []
  use(slot)
  await sleep(300)
  const mid = await run('/gems bow', 900)
  letGo()
  await sleep(500)
  const said = await run('/gems bow', 200)
  const rest = c.got.client_start_item_cooldown || []
  check('it is in use while the button is down', mid.some(t => /In use: gems:ruby_bow for \d+ ticks/.test(t)) && said.some(t => t.includes('In use: nothing')), short(mid) + ' ' + short(said))
  check('letting go shoots an arrow, and the bow rests', arrows().length === 1 && rest.length === 1 && rest[0].category === 'gems:ruby_bow' && rest[0].duration === 20, short(arrows()) + ' ' + short(rest))
  const worn = await run('/data get entity BedPlug SelectedItem.components."minecraft:damage"')
  check('and wears', worn.some(t => /: 1$/.test(t.replace(/§./g, ''))), short(worn))
  c.got.add_entity = []
  // (Two ticks of drawing shoot nothing, three do.)
  use(slot); await sleep(40); letGo(); await sleep(300)
  check('a tug shoots nothing', arrows().length === 0, short(arrows()))
  await run('/kill @e[type=arrow]')
  await run('/gamemode creative BedPlug')
  await run('/clear')
}

// Plugin tools that are complete tools (API 0.53): the item list tells the game what repairs
// each and which enchantments it takes; the enchanting table has offers for one, the anvil
// repairs it with rubies and with nothing else, the grindstone makes one of two, a book goes
// on the bow, and the ruby axe strips a log.
async function gemWork(c, run, eye, reg, rid) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const item = n => reg.find(i => i.name === `gems:${n}`)
  const comps = n => { const i = item(n); return i ? plain(i.nbt).components : {} }
  const [pick, axe, sword, bow] = ['ruby_pickaxe', 'ruby_axe', 'ruby_sword', 'ruby_bow'].map(comps)
  const mends = b => ((b['minecraft:repairable'] || {}).repair_items || []).map(e => [e.items.map(i => i.name).join(), e.repair_amount])
  check('the game is told that rubies repair a plugin\'s tools, a quarter each', ['ruby_pickaxe', 'ruby_axe', 'ruby_sword', 'ruby_bow'].every(n => short(mends(comps(n))) ===
    short([['gems:' + n, 'context.other->query.remaining_durability'], ['gems:ruby', 'query.max_durability * 0.25']])), short(mends(axe)) + ' ' + short(mends(bow)))
  const takes = b => { const p = b.item_properties || {}; return [p.enchantable_slot, p.enchantable_value] }
  check('and which enchantments each takes', short([pick, axe, sword, bow].map(takes)) === '[["pickaxe",14],["axe",14],["sword",10],["bow",1]]', short([pick, axe, sword, bow].map(takes)))

  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z), at = { x: fx, y: fy, z: fz + 2 }, spot = `${at.x} ${at.y} ${at.z}`
  const area = `/fill ${fx - 2} ${fy} ${fz + 1} ${fx + 2} ${fy + 2} ${fz + 4} minecraft:air`
  const inv = {}   // hotbar slot -> what the server last said is there
  const seen = () => { for (const p of c.got.inventory_slot || []) if (p.window_id === 'inventory' && p.slot < 9) inv[p.slot] = p.item; c.got.inventory_slot = [] }
  const put = async (n, what, count) => { seen(); await run(`/item replace entity BedPlug hotbar.${n} with ${what} ${count || 1}`, 350); seen(); return inv[n] }
  const click = async held => {
    const it = held === undefined ? { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } } : inv[held]
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: at, face: 1, hotbar_slot: held || 0, hand: 'main_hand',
        held_item: it, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(500)
  }
  let opened = null
  const open = async (block, type) => {
    await run(`/setblock ${spot} ${block}`, 300)
    c.got.container_open = []
    await click()
    opened = (c.got.container_open || []).find(p => p.window_type === type)
    return !!opened
  }
  const close = async () => {
    if (opened) c.queue('container_close', { window_id: opened.window_id, window_type: opened.window_type, server: false })
    opened = null
    await sleep(300)
    await run(`/setblock ${spot} minecraft:air`, 200); await run('/clear', 300); seen()
  }
  let nextReq = -7301
  const request = async (actions, names) => {
    const id = nextReq; nextReq -= 2
    c.got.item_stack_response = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: names || [], cause: 'chat_public' }] })
    await sleep(450)
    return (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id)
  }
  const ok = r => !!r && r.status === 'ok'
  const slotOf = (r, container, index) => {
    const g = r && r.containers && r.containers.find(g => g.slot_type.container_id === container)
    return g && g.slots.find(s => s.slot === index)
  }
  // Hotbar slot -> a slot of the open screen; gives back the stack's id there.
  const move = async (n, count, container, s) => {
    const r = await request([{ type_id: 'place', legacy_type_id: 1, count, source: slot('hotbar', n, (inv[n] || {}).stack_id || 0), destination: slot(container, s, 0) }])
    return ok(r) ? (slotOf(r, container, s) || {}).item_stack_id : undefined
  }
  const has = async (n, what) => (await run(`/execute if items entity BedPlug hotbar.${n} ${what}`)).some(t => t.includes('Test passed'))
  const unzig = v => v >= 0 ? v * 2 : -v * 2 - 1

  await run('/clear'); await run(area); await run('/gamemode creative BedPlug')
  // The table: offers for a pickaxe, and one of them taken.
  await put(0, 'gems:ruby_pickaxe'); await put(1, 'minecraft:lapis_lazuli', 10)
  c.got.player_enchant_options = []
  let up = await open('minecraft:enchanting_table', 'enchantment')
  let a = await move(0, 1, 'enchanting_input', 14), b = await move(1, 10, 'enchanting_lapis', 15)
  await sleep(300)
  const offers = (c.got.player_enchant_options || []).filter(p => p.options.length > 0).pop()
  const best = offers && offers.options[offers.options.length - 1]
  let r = best && await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: unzig(best.option_id), times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('enchanting_input', 14, a) },
    { type_id: 'place', legacy_type_id: 1, count: 1, source: slot('creative_output', 50, 0), destination: slot('enchanting_input', 14, 0) }])
  const done = slotOf(r, 'enchanting_input', 14)
  const back = done && await request([{ type_id: 'take', legacy_type_id: 0, count: 1, source: slot('enchanting_input', 14, done.item_stack_id), destination: slot('hotbar', 4, 0) }])
  const got = await run('/data get entity BedPlug Inventory')
  const names = [...got.join(' ').replace(/§./g, '').split('"minecraft:enchantments": {').pop().split('}')[0].matchAll(/"minecraft:([a-z_]+)": \d+/g)].map(m => m[1])
  check('the enchanting table offers a Bedrock player a pickaxe\'s enchantments for a ruby one', up && a !== undefined && b !== undefined && offers && ok(r) && ok(back) && names.length >= 1 &&
    names.every(n => ['efficiency', 'unbreaking', 'fortune', 'silk_touch'].includes(n)), short(offers) + ' ' + short(r) + ' ' + short(names))
  await close()

  // The anvil: four rubies make a worn sword whole; a diamond does nothing.
  await put(0, 'gems:ruby_sword[minecraft:damage=1200]'); await put(1, 'gems:ruby', 5)
  up = await open('minecraft:anvil', 'anvil')
  a = await move(0, 1, 'anvil_input', 1); b = await move(1, 5, 'anvil_material', 2)
  const forge = (first, second, count, to) => request([{ type_id: 'optional', legacy_type_id: 15, recipe_network_id: 0, filtered_string_index: 0 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('anvil_input', 1, first) }, { type_id: 'consume', legacy_type_id: 5, count, source: slot('anvil_material', 2, second) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', to, 0) }], [''])
  r = await forge(a, b, 4, 5)
  const whole = await has(5, 'gems:ruby_sword[!minecraft:damage]') || await has(5, 'gems:ruby_sword[minecraft:damage=0]')
  const rest = slotOf(r, 'anvil_material', 2)
  check('an anvil repairs a ruby sword with four rubies', up && ok(r) && whole && rest && rest.count === 1, up + ' ' + short(r) + ' ' + whole)
  await close()
  await put(0, 'gems:ruby_sword[minecraft:damage=1200]'); await put(1, 'minecraft:diamond', 5)
  up = await open('minecraft:anvil', 'anvil')
  a = await move(0, 1, 'anvil_input', 1); b = await move(1, 5, 'anvil_material', 2)
  r = await forge(a, b, 4, 5)
  check('and not with diamonds', up && r && !ok(r), up + ' ' + short(r))
  await close()
  await put(0, 'gems:ruby_bow'); await put(1, 'minecraft:enchanted_book[minecraft:stored_enchantments={"minecraft:power":4}]')
  up = await open('minecraft:anvil', 'anvil')
  a = await move(0, 1, 'anvil_input', 1); b = await move(1, 1, 'anvil_material', 2)
  r = await forge(a, b, 1, 5)
  const strong = await has(5, 'gems:ruby_bow[minecraft:enchantments~[{enchantments:"minecraft:power",levels:4}]]')
  check('a book of Power goes on the ruby bow', up && ok(r) && strong, up + ' ' + short(r) + ' ' + strong)
  await close()

  // The grindstone makes one of two.
  await put(0, 'gems:ruby_axe[minecraft:damage=700]'); await put(1, 'gems:ruby_axe[minecraft:damage=600]')
  up = await open('minecraft:grindstone', 'grindstone')
  a = await move(0, 1, 'grindstone_input', 16); b = await move(1, 1, 'grindstone_additional', 17)
  r = await request([{ type_id: 'craft_grindstone_request', legacy_type_id: 16, recipe_network_id: 0, times_crafted: 1, cost: 0 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('grindstone_input', 16, a) }, { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('grindstone_additional', 17, b) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 5, 0) }])
  const one = await has(5, 'gems:ruby_axe[minecraft:damage=460]')
  check('a grindstone makes one ruby axe of two worn ones', up && ok(r) && one, up + ' ' + short(r) + ' ' + one)
  await close()

  // The smithing table puts a trim on a plugin's helmet (API 0.56), which the game takes for one
  // of its own that can be trimmed by its tag.
  const tags = n => { const i = item(n); return i ? JSON.stringify(plain(i.nbt)) : '' }
  const cd = (c.got.crafting_data || [])[0] || {}
  const trim = (cd.smithing_trim_recipes || []).find(r => (r.template || {}).name === 'minecraft:coast_armor_trim_smithing_template' || (r.template || {}).tag === 'minecraft:trim_templates')
  await put(0, 'minecraft:coast_armor_trim_smithing_template'); await put(1, 'gems:ruby_helmet[minecraft:damage=7]'); await put(2, 'minecraft:gold_ingot')
  up = await open('minecraft:smithing_table', 'smithing_table')
  const [ta, tb, tc] = [await move(0, 1, 'smithing_table_template', 53), await move(1, 1, 'smithing_table_input', 51), await move(2, 1, 'smithing_table_material', 52)]
  r = trim && await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: trim.network_id, times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('smithing_table_template', 53, ta) }, { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('smithing_table_input', 51, tb) },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('smithing_table_material', 52, tc) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 5, 0) }])
  const trimmed = await has(5, 'gems:ruby_helmet[minecraft:damage=7,minecraft:trim={material:"minecraft:gold",pattern:"minecraft:coast"}]')
  check('the smithing table puts a trim on the ruby helmet', up && trim && ok(r) && trimmed && tags('ruby_helmet').includes('minecraft:trimmable_armors') && !tags('ruby_shield').includes('trimmable'),
    up + ' ' + short(trim) + ' ' + short([ta, tb, tc]) + ' ' + short(r) + ' ' + trimmed)
  await close()

  // The axe on a log, in survival: stripped, with the sound of it, and the axe wears.
  await run('/effect give BedPlug minecraft:resistance 60 4 true')
  await run('/gamemode survival BedPlug')
  await put(0, 'gems:ruby_axe')
  c.queue('mob_equipment', { runtime_entity_id: rid, item: inv[0], slot: 0, selected_slot: 0, window_id: 'inventory' })
  await run(`/setblock ${spot} minecraft:oak_log`, 300)
  c.got.level_sound_event = []
  await click(0)
  const bare = (await run(`/execute if block ${spot} minecraft:stripped_oak_log`)).some(t => t.includes('Test passed'))
  const worn = await has(0, 'gems:ruby_axe[minecraft:damage=1]')
  check('the ruby axe strips a log and wears down', bare && worn, bare + ' ' + worn + ' ' + short((c.got.level_sound_event || []).map(p => p.sound_id)))
  // A trunk of three at one blow while sneaking (`break-block-as`), a use for each log.
  await run(`/fill ${at.x} ${at.y} ${at.z} ${at.x} ${at.y + 2} ${at.z} minecraft:oak_log`, 300)
  const low = more => Object.assign({ input_data: ['vertical_collision', 'sneaking', 'sneak_down'] }, more)
  const blow = action => low({ block_action: [{ action, position: at, face: 1 }] })
  for (let i = 0; i < 3; i++) { input(c, eye, low()); await sleep(50) }
  c.got.level_event = []
  input(c, eye, blow('start_break'))
  for (let i = 1; i < 16; i++) { await sleep(50); input(c, eye, i < 12 ? blow('crack_break') : i === 12 ? blow('predict_break') : low()) }
  await sleep(300)
  const broke = (c.got.level_event || []).filter(e => e.event === 'particle_destroy_block' || e.event === 2001).map(e => Math.floor(e.position.y) - at.y).sort()
  const cut = (await run(`/execute if blocks ${at.x} ${at.y} ${at.z} ${at.x} ${at.y + 2} ${at.z} ${at.x + 1} ${at.y} ${at.z} all`)).some(t => t.includes('Test passed'))
  const tired = await has(0, 'gems:ruby_axe[minecraft:damage=4]')
  check('sneaking with the ruby axe takes a whole trunk, a use for each log', cut && tired, cut + ' ' + tired + ' ' + short(broke) + ' ' + short([...new Set((c.got.level_event || []).map(e => e.event))]))
  for (let i = 0; i < 2; i++) { input(c, eye); await sleep(50) }
  await run('/gamemode creative BedPlug'); await run('/effect clear BedPlug'); await run(area); await run('/clear')
}

// The wand hits a log and digs nothing: the game, which breaks the block by itself, gets it
// back in creative mode at once and in survival when it says it is through.
async function gemTaps(c, run, eye) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const log = { x: fx + 2, y: fy, z: fz }, at = [log.x, log.y, log.z].join(' ')
  await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5} -90 37`, 500)
  await run(`/setblock ${at} minecraft:oak_log`)
  await run('/item replace entity BedPlug weapon.mainhand with gems:wand')
  const act = (action, face) => input(c, eye, { block_action: [{ action, position: log, face }] })
  const back = () => (c.got.update_block || []).filter(p => p.position.x === log.x && p.position.y === log.y && p.position.z === log.z && p.layer === 0).length
  const taps = []
  // (Twice in creative mode: there every click is a hit of its own.)
  for (const mode of ['creative', 'creative', 'survival']) {
    await run(`/gamemode ${mode}`)
    if (mode === 'survival') act('abort_break', 4)
    c.got.text = []; c.got.update_block = []
    act('start_break', 4)
    await sleep(300)
    if (mode === 'survival') { c.got.update_block = []; act('predict_break', 4); await sleep(300) }
    const said = (c.got.text || []).map(t => t.message).filter(t => /taps/.test(t)), sent = back()
    taps.push([said, sent, (await run(`/execute if block ${at} minecraft:oak_log`)).some(t => t.includes('Test passed'))])
  }
  check('a plugin keeps a block whole when a player hits it, and the player gets it back', taps.every(([said, sent, there]) => said.length === 1 && said[0].includes('the west side of minecraft:oak_log[axis=y], a log') && sent >= 1 && there), short(taps))
  await run('/gamemode creative')
  await run(`/setblock ${at} minecraft:air`)
  await run('/clear')
}

// Blocks that move as one (API 0.23): a Bedrock player gets a falling block that does not fall
// for each. The game never moves one of those, so once they move an unseen fox holds each in its
// place, under the block's other number: that glides, and is told how to turn the log.
async function gemStructure(c, run, eye) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z), x = fx + 4
  await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5} -90 0`)
  await run(`/fill ${x - 1} ${fy} ${fz} ${x + 1} ${fy + 8} ${fz} minecraft:air`)
  await run(`/fill ${x} ${fy} ${fz} ${x} ${fy + 2} ${fz} minecraft:oak_log`)
  c.got.add_entity = []; c.got.move_entity = []; c.got.set_entity_data = []; c.got.remove_entity = []; c.got.animate_entity = []; c.got.mob_equipment = []
  const r = await run('/gems swing', 3000)
  const seen = (c.got.add_entity || []).filter(p => p.entity_type !== 'minecraft:slime') // they come and go here
  const added = seen.filter(p => p.entity_type === 'minecraft:falling_block')
  const ids = added.map(p => String(p.runtime_id))
  const meta = (list, key) => { const m = (list || []).find(m => m.key === key); return m && m.value }
  const log = axis => blockHashState('minecraft:oak_log', 'pillar_axis', axis) | 0
  const first = added.slice(0, 3).map(p => [meta(p.metadata, 'variant'), p.position.x, p.position.y, p.position.z])
  const own = i => BigInt(i) & ~0x20000000n
  const foxes = seen.filter(p => p.entity_type === 'minecraft:fox')
  check('the logs come as falling blocks in their places, and nothing else does', r.some(t => t.includes('3 blocks are on their way')) && added.length === 3 && seen.length === added.length + foxes.length &&
    JSON.stringify(first.map(f => f[0])) === JSON.stringify([0, 1, 2].map(() => log('y'))) && first.every(f => Math.abs(f[1] - (x + 0.5)) < 0.4 && Math.abs(f[3] - (fz + 0.5)) < 1e-3),
    short(r) + ' ' + short(first) + ' want ' + log('y') + ' ' + short(seen.map(p => p.entity_type)))
  const removed = (c.got.remove_entity || []).map(p => String(p.entity_id_self))
  check('as they start to move a fox holds each, unseen, and the falling blocks go', foxes.length === 3 && foxes.every(f => { const b = added.find(p => own(p.runtime_id) === own(f.runtime_id)); return b && b.runtime_id !== f.runtime_id && removed.includes(String(b.unique_id)) &&
    (meta(f.metadata, 'flags') || {}).invisible && (c.got.mob_equipment || []).some(e => String(e.runtime_entity_id) === String(f.runtime_id) && e.item.network_id) }), short(foxes.map(p => [p.runtime_id, p.position])))
  const ways = foxes.map(f => [f.position, ...(c.got.move_entity || []).filter(m => String(m.runtime_entity_id) === String(f.runtime_id)).map(m => m.position)].map(p => [p.x - x, p.y - fy, p.z - fz].map(v => Math.round(v * 100) / 100)))
  const ends = ways.map(w => w[w.length - 1]).sort((a, b) => a[0] - b[0])
  const hop = w => Math.max(...w.slice(1).map((p, i) => Math.hypot(...p.map((v, k) => v - w[i][k]))))
  check('they glide to where they end up', ways.every(w => w.length > 8 && hop(w) < 0.6) && ends.every((e, i) => Math.abs(e[0] - i + 0.5) < 0.05 && Math.abs(e[1] - 1) < 0.05 && Math.abs(e[2] - 0.5) < 0.05), short(ways.map(w => [w.length, hop(w)])) + ' ' + short(ends))
  // (How to follow is said once, or again a second later; then come numbers for the angles.)
  const poses = foxes.map(f => new Set((c.got.animate_entity || []).filter(a => (a.runtime_entity_ids || []).some(i => String(i) === String(f.runtime_id)) && /head_position_x/.test(a.stop_condition || a.stop_expression || '')).map(a => a.stop_condition || a.stop_expression)).size)
  const angles = foxes.map(f => (c.got.set_entity_data || []).filter(d => String(d.runtime_entity_id) === String(f.runtime_id) && (d.metadata || []).some(m => ['variant', 'mark_variant', 'skin_id'].includes(m.key))).length)
  check('and turn on the way', poses.every(n => n === 1) && angles.every(n => n > 8), short(poses) + short(angles) + short((c.got.animate_entity || [])[0]))
  const lying = []
  for (const dx of [-1, 0, 1]) lying.push((await run(`/execute if block ${x + dx} ${fy + 1} ${fz} minecraft:oak_log[axis=x]`)).some(t => t.includes('Test passed')))
  const gone = (c.got.remove_entity || []).map(p => String(p.entity_id_self))
  check('then they are blocks again, and the falling blocks are gone', lying.every(Boolean) && [...added, ...foxes].every(p => gone.includes(String(p.unique_id))), short(lying) + ' ' + short(gone))
  await run(`/fill ${x - 1} ${fy} ${fz} ${x + 1} ${fy + 2} ${fz} minecraft:air`)
}

// Clicks on blocks of a moving structure (API 0.50): an unseen stand with a box of its own for
// the lever and for the barrel of a cart, which go along with it.
async function gemCart(c, run, eye, rid) {
  const x = Math.floor(eye.x) + 0.5, y = Math.round(eye.y - 1.62) + 0.5, z = Math.floor(eye.z) + 0.5
  await run(`/tp BedPlug ${x} ${y - 0.5} ${z} 0 0`)
  await run('/clear')
  // (The client says where it looks: south, as the command had it.)
  for (let i = 0; i < 4; i++) { input(c, eye, { pitch: 0, yaw: 0 }); await sleep(50) }
  c.got.add_entity = []; c.got.move_entity = []; c.got.remove_entity = []
  let r = await run('/gems cart', 700)
  const added = c.got.add_entity || []
  const value = (p, key) => { const m = (p.metadata || []).find(m => m.key === key); return m && m.value }
  const stands = added.filter(p => p.entity_type === 'minecraft:armor_stand')
  const dx = p => p.position.x - x
  const [barrel, lever] = [stands.find(p => dx(p) < 0), stands.find(p => dx(p) > 0)]
  const sizes = stands.map(p => [value(p, 'boundingbox_width'), value(p, 'boundingbox_height')])
  check('a cart comes with a box to click on for its lever and one for its barrel', r.some(t => t.includes('A cart')) && added.filter(p => p.entity_type === 'minecraft:falling_block').length === 5 &&
    stands.length === 2 && barrel && lever && sizes.every(s => s[0] > 0.2 && s[0] <= 1.1), short(r) + ' ' + short(added.map(p => [p.entity_type, p.position])) + ' ' + short(sizes))
  if (!barrel || !lever) return
  const click = async (p, action, id, count) => {
    c.got.text = []
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
      transaction_data: { entity_runtime_id: BigInt(p.runtime_id), action_type: action, hotbar_slot: 0, hand: 'main_hand',
        held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 } } } })
    await sleep(400)
    return (c.got.text || []).map(t => t.message)
  }
  await run('/item replace entity BedPlug weapon.mainhand with minecraft:bread 2')
  const took = await click(barrel, 'interact')
  const told = await click(barrel, 'attack')
  const held = async () => (await run('/data get entity BedPlug SelectedItem')).map(t => t.replace(/§./g, ''))
  const left = await held()
  await run('/clear')
  const gave = await click(barrel, 'interact')
  const back = await held()
  check('its barrel takes what a Bedrock player holds, says what is in it, and gives it back', took.some(t => t.includes('In goes one minecraft:bread')) && told.some(t => t.includes('In the barrel: 1 minecraft:bread')) &&
    left.some(t => t.includes('count: 1')) && gave.some(t => t.includes('Out comes one')) && back.some(t => t.includes('minecraft:bread')), short([took, told, left, gave, back]))
  c.got.move_entity = []; c.got.set_entity_data = []; c.got.add_entity = []; c.got.remove_entity = []
  // (Something unseen holds each plank from now on, by the block's other number. A lever is a
  // picture in a hand, so it stays a falling block that comes anew in short steps.)
  const own = i => BigInt(i) & ~0x20000000n
  const isBlock = p => p.entity_type === 'minecraft:falling_block' && added.some(a => a.entity_type === 'minecraft:falling_block' && own(a.runtime_id) === own(p.runtime_id))
  const variants = new Map(added.filter(isBlock).map(p => [own(p.runtime_id), value(p, 'variant')]))
  const cartX = async () => Number(((await run(`/data get entity @e[type=block_display,x=${x},y=${y},z=${z + 2},distance=..20,sort=nearest,limit=1] Pos`)).join(' ').replace(/§./g, '').match(/\[(-?[\d.]+)d/) || [])[1])
  const begin = await cartX()
  const off = await click(lever, 'interact')
  await sleep(500)
  const stops = await click(lever, 'interact')
  const far = p => { const l = (c.got.move_entity || []).filter(m => String(m.runtime_entity_id) === String(p.runtime_id)); return l.length ? l[l.length - 1].position.x - p.position.x : 0 }
  await sleep(500)
  const came = (c.got.add_entity || []).filter(isBlock), flips = []
  for (const p of came) if (variants.get(own(p.runtime_id)) !== value(p, 'variant')) { variants.set(own(p.runtime_id), value(p, 'variant')); flips.push(value(p, 'variant')) }
  check('its lever flips, sets it off and stops it, and the boxes go along', off.some(t => t.includes('Off it goes')) && stops.some(t => t.includes('It stops')) && far(lever) > 0.8 && far(lever) < 3 &&
    flips.length === 2 && flips[0] !== flips[1], short([off, stops, far(lever), far(barrel), flips]))
  const ran = await cartX() - begin
  const holders = (c.got.add_entity || []).filter(p => p.entity_type === 'minecraft:fox')
  const ways = holders.map(f => [f.position, ...(c.got.move_entity || []).filter(m => String(m.runtime_entity_id) === String(f.runtime_id)).map(m => m.position)].map(p => p.x))
  const start = f => added.find(p => isBlock(p) && own(p.runtime_id) === own(f.runtime_id))
  const went = (c.got.remove_entity || []).map(p => String(p.entity_id_self))
  check('its planks and its barrel glide along, each held by something unseen, and the falling blocks go', holders.length === 4 && holders.every((f, i) => start(f) && went.includes(String(start(f).unique_id)) &&
    Math.abs(ways[i][ways[i].length - 1] - start(f).position.x - ran) < 0.05 && ways[i].slice(1).every((v, k) => v - ways[i][k] < 0.5)), short([ran, ways.map(w => [w.length, w[w.length - 1] - w[0]]), went.length]))
  const hung = came.filter(p => !holders.some(f => own(f.runtime_id) === own(p.runtime_id))), hops = hung.map((p, i) => i ? p.position.x - hung[i - 1].position.x : 0)
  check('its lever goes along in short steps, each as a new actor', hung.length >= 3 && hops.every(h => h < 0.8) && hung.every((p, i) => !i || p.runtime_id !== hung[i - 1].runtime_id), short(hops))
  // One can stand on it (API 0.55): its blocks are as solid as boats and as high as they are,
  // and whoever stands on it is taken along by their speed, which a server sets.
  const blocks = added.filter(p => p.entity_type === 'minecraft:falling_block')
  // (By their numbers: the library's names for the second word are off by a few.)
  const flag = (p, word, bit) => { const m = value(p, word); return !!m && (BigInt(m._value) >> BigInt(bit) & 1n) === 1n }
  check('and none falls on the client: no gravity, and no AI', blocks.every(p => !flag(p, 'flags', 49) && flag(p, 'flags', 16)), short(blocks.map(p => value(p, 'flags'))))
  const [stackable, collidable] = [p => flag(p, 'flags', 37), p => flag(p, 'flags_extended', 121 - 64)]
  const solidly = holders.filter(p => stackable(p) && collidable(p) && Math.abs(value(p, 'boundingbox_width') - 1) < 0.01 && Math.abs(value(p, 'boundingbox_height') - 1) < 0.01)
  check('and what holds them is as solid', solidly.length === 4, short(holders.map(p => [value(p, 'boundingbox_width'), value(p, 'boundingbox_height')])))
  const solid = blocks.filter(p => stackable(p) && collidable(p)).map(p => [value(p, 'boundingbox_width'), value(p, 'boundingbox_height')])
  check('its planks and its barrel are solid, a block wide and high, and its lever is not', solid.length === 4 && solid.every(s => Math.abs(s[0] - 1) < 0.01 && Math.abs(s[1] - 1) < 0.01), short(blocks.map(p => [stackable(p), collidable(p), value(p, 'boundingbox_width'), value(p, 'boundingbox_height')])))
  c.got.add_entity = []; c.got.remove_entity = []
  const from = await cartX()
  if (!(from > x && from < x + 5)) { check('a player who stands on it rides along', false, 'no cart at ' + from); return }
  await run(`/tp BedPlug ${from} ${y + 0.5} ${z + 2} -90 50`)
  const me = { x: from, y: y + 0.5 + 1.62, z: z + 2 }
  let speed = 0, pushes = 0
  // (Twenty in a second as the game takes them, however long one of them needs here.)
  const steps = async n => {
    const since = Date.now()
    for (let i = 1; i <= n; i++) {
      for (const p of c.got.set_entity_motion || []) if (String(p.runtime_entity_id) === String(rid)) { speed = p.velocity.x; pushes++ }
      c.got.set_entity_motion = []
      me.x += speed; speed *= 0.546
      input(c, me, { pitch: 50, yaw: -90, position: { ...me } })
      await sleep(Math.max(1, since + 50 * i - Date.now()))
    }
  }
  await steps(10)
  const pull = () => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: BigInt(lever.runtime_id), action_type: 'interact', hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: me, click_pos: { x: 0, y: 0, z: 0 } } } })
  c.got.text = []; pushes = 0
  pull(); await steps(40); pull(); await steps(10)
  const [rode, to] = [me.x - from, await cartX()]
  const legs = (c.got.animate_entity || []).filter(p => p.controller === 'flint.aboard').map(p => p.animation.split('.').pop())
  check('their legs stand still as long as it goes', short(legs.slice(-2)) === short(['aboard', 'rest']), short(legs))
  check('a player who stands on it rides along', pushes >= 25 && to - from > 2.5 && Math.abs(rode - (to - from)) < 0.45, short([from, to, rode, pushes]))
  // A menu aboard opens on the chest of an unseen cart that rides on the player: a chest in the world would stay behind.
  const shown = (c.got.add_entity || []).length
  c.got.container_open = []; c.got.set_entity_link = []; c.got.update_block = []; c.got.inventory_content = []
  if (!(await run('/shop', 600)).some(t => /unknown/i.test(t))) {
    const box = (c.got.add_entity || []).slice(shown).find(p => p.entity_type === 'minecraft:chest_minecart')
    const open = (c.got.container_open || [])[0] || {}, link = ((c.got.set_entity_link || [])[0] || {}).link || {}
    const items = (c.got.inventory_content || []).find(p => p.window_id === open.window_id) || { input: [] }
    check('a menu aboard opens on a chest that goes along, not on a block', box && String(open.runtime_entity_id) === String(box.unique_id) && value(box, 'nametag') === '§8Shop' && value(box, 'container_base_size') === 27 &&
      String(link.ridden_entity_id) === String(rid) && String(link.rider_entity_id) === String(box.unique_id) && items.input.length === 27 && !(c.got.update_block || []).length,
      short([box && [box.unique_id, box.metadata], open, link, items.input.length, c.got.update_block]))
    const went = (c.got.remove_entity || []).length
    c.queue('container_close', { window_id: open.window_id, window_type: 'container', server: false })
    await sleep(400)
    check('and it goes when the menu is closed', box && (c.got.remove_entity || []).slice(went).some(p => String(p.entity_id_self) === String(box.unique_id)), short((c.got.remove_entity || []).slice(went)))
  }
  await run(`/kill @e[type=block_display,x=${x},y=${y},z=${z},distance=..20]`, 500)
  // (They come and go with the distance as well.)
  const boxes = [barrel, lever, ...(c.got.add_entity || []).filter(p => p.entity_type === 'minecraft:armor_stand')].map(p => String(p.unique_id))
  const gone = (c.got.remove_entity || []).map(p => String(p.entity_id_self))
  check('and the boxes go when the cart does', boxes.every(id => gone.filter(g => g === id).length >= boxes.filter(b => b === id).length), short([boxes, gone]))
  await run(`/tp BedPlug ${x} ${y - 0.5} ${z} 0 0`)
  await run('/clear')
}

// Blocks that are not full cubes (API 0.18): boxes to walk against and point at in the
// block list, geometry in the pack, for one with a model the model's own with its pictures.
async function gemShapes(c, run, eye, defs, files) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const parts = n => { const d = defs.find(b => b.name === n); return d ? plain(d.state.value.components) : {} }
  const [rod, stand, shaft, grate] = ['ruby_rod', 'pedestal', 'drive_shaft', 'ruby_grate'].map(n => parts(`gems:${n}`))
  const box = p => { const b = p['minecraft:collision_box'], s = p['minecraft:selection_box']; return b && s && [b.enabled, b.boxes.map(x => [x.minX, x.minY, x.minZ, x.maxX, x.maxY, x.maxZ]), s.enabled, s.origin, s.size] }
  const thin = '[1,[[6,0,6,10,16,10]],1,[-2,0,-2],[4,16,4]]'
  check('a rod and a slab have boxes of their own, a full cube has none', JSON.stringify(box(rod)) === thin && JSON.stringify(box(shaft)) === thin &&
    JSON.stringify(box(stand)) === '[1,[[0,0,0,16,8,16]],1,[-8,0,-8],[16,8,16]]' && !box(grate), short([box(rod), box(stand), box(shaft), box(grate)]))
  const geo = {}, files_ = Object.keys(files).filter(f => f.startsWith('models/blocks/') && f.endsWith('.json')).sort()
  for (const f of files_) { try { const g = JSON.parse(files[f])['minecraft:geometry'][0]; geo[g.description.identifier] = g.bones[0].cubes } catch (e) { console.log('ERR', f, e.message) } }
  check('the pack has the geometry of each', JSON.stringify(Object.keys(geo).filter(n => !/^geometry\.flint_(slab|stairs|door|trapdoor|gate|fence|wall|pane|sheet|plate|rail|graves_|parlour_)/.test(n)).sort()) === '["geometry.flint_gems_pedestal","geometry.flint_gems_shaft","geometry.flint_rod"]' &&
    rod['minecraft:geometry'].identifier === 'geometry.flint_rod' && stand['minecraft:geometry'].identifier === 'geometry.flint_gems_pedestal' &&
    JSON.stringify([geo['geometry.flint_rod'][0].origin, geo['geometry.flint_rod'][0].size]) === '[[-2,0,-2],[4,16,4]]' && geo['geometry.flint_gems_pedestal'].length === 4, short(files_) + ' ' + short(Object.keys(geo)))
  // Every picture the faces name is one of the block's materials, which is in the atlas and
  // in the pack.
  let terrain = {}
  try { terrain = JSON.parse(files['textures/terrain_texture.json']).texture_data } catch (e) {}
  const named = new Set((geo['geometry.flint_gems_pedestal'] || []).flatMap(q => Object.values(q.uv).map(f => f.material_instance)))
  const looks = (stand['minecraft:material_instances'] || {}).materials || {}
  const drawn = [...named].map(n => [n, looks[n] && looks[n].texture, looks[n] && terrain[looks[n].texture] && !!files[`${terrain[looks[n].texture].textures}.png`]])
  check('the pedestal is drawn with its model\'s pictures', JSON.stringify(drawn.sort()) === '[["ruby","flint_gems_pedestal.ruby",true],["stone","flint_gems_pedestal.stone",true]]' &&
    new Set(Object.values(looks).map(l => l.render_method)).size === 1, short(drawn) + ' ' + short(looks))
  // Turned a way each is its own block to the game, as any block that turns.
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z), spot = { x: fx + 1, y: fy, z: fz }
  const sent = []
  for (const [n, prop, v] of [['gems:pedestal', 'facing', 'east'], ['gems:ruby_rod', 'axis', 'z']]) {
    c.got.update_block = []
    await run(`/setblock ${spot.x} ${spot.y} ${spot.z} ${n}[${prop}=${v}]`)
    const ids = (c.got.update_block || []).filter(p => p.position.x === spot.x && p.position.y === spot.y && p.position.z === spot.z && p.layer === 0).map(p => p.block_runtime_id >>> 0)
    sent.push(ids.length >= 1 && ids.every(h => h === blockHashState(n, `flint:${prop}`, v)))
  }
  check('they are sent under their own ids', sent.every(Boolean), short(sent))
  await run(`/setblock ${spot.x} ${spot.y} ${spot.z} minecraft:air`)
}

// Stairs and slabs of a plugin (API 0.51): vanilla's properties, for each state boxes and a
// geometry that lie as it does, and placed and joined as vanilla's are.
async function gemCuts(c, run, eye, defs, files, reg, rid) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const of = n => { const d = defs.find(b => b.name === n); return d ? plain(d.state) : {} }
  const stairs = of('gems:ruby_brick_stairs'), slab = of('gems:ruby_brick_slab')
  const props = b => (b.properties || []).map(p => [p.name, p.enum])
  check('stairs and slabs have vanilla\'s properties', short(props(stairs)).length > 0 && JSON.stringify(props(stairs).map(p => [p[0], [...p[1]].sort()])) === JSON.stringify([
    ['flint:facing', ['east', 'north', 'south', 'west']], ['flint:half', ['bottom', 'top']], ['flint:shape', ['inner_left', 'inner_right', 'outer_left', 'outer_right', 'straight']]]) &&
    JSON.stringify(props(slab)) === '[["flint:type",["bottom","top","double"]]]' && stairs.permutations.length === 39 && slab.permutations.length === 2, short(props(stairs)) + ' ' + short(props(slab)))
  const made = new Set()
  for (const f of Object.keys(files).filter(f => f.startsWith('models/blocks/') && f.endsWith('.json'))) for (const g of JSON.parse(files[f])['minecraft:geometry']) made.add(g.description.identifier)
  const looks = [stairs, slab].flatMap(b => [b.components, ...b.permutations.map(p => p.components)]).map(p => p['minecraft:geometry'].identifier)
  check('each state has a geometry the pack has, or is a full block', new Set(looks).size >= 20 && looks.every(n => made.has(n) || n === 'minecraft:geometry.full_block'), short([...new Set(looks)].filter(n => !made.has(n))))
  // What a player walks against in a state: the volume of its boxes, and whether a spot of the
  // block (in sixteenths) is in one of them.
  const boxes = (b, cond) => ((b.permutations.find(p => p.condition === cond) || b).components['minecraft:collision_box'] || {}).boxes || []
  const room = l => l.reduce((n, x) => n + (x.maxX - x.minX) * (x.maxY - x.minY) * (x.maxZ - x.minZ), 0) / 4096
  const inside = (l, x, y, z) => l.some(b => b.minX < x && x < b.maxX && b.minY < y && y < b.maxY && b.minZ < z && z < b.maxZ)
  const cond = (f, h, s) => `query.block_state('flint:facing') == '${f}' && query.block_state('flint:half') == '${h}' && query.block_state('flint:shape') == '${s}'`
  const north = boxes(stairs, ''), east = boxes(stairs, cond('east', 'bottom', 'straight')), hung = boxes(stairs, cond('east', 'top', 'straight'))
  const inner = boxes(stairs, cond('north', 'bottom', 'inner_left')), outer = boxes(stairs, cond('north', 'bottom', 'outer_left'))
  check('their boxes lie as the stairs do', room(north) === 0.75 && inside(north, 8, 12, 4) && !inside(north, 8, 12, 12) && room(east) === 0.75 && inside(east, 12, 12, 8) && !inside(east, 4, 12, 8) &&
    room(hung) === 0.75 && inside(hung, 12, 4, 8) && !inside(hung, 4, 4, 8) && room(inner) === 0.875 && !inside(inner, 12, 12, 12) && inside(inner, 4, 12, 12) &&
    room(outer) === 0.625 && inside(outer, 4, 12, 4) && !inside(outer, 12, 12, 4), short([north, east, hung, inner, outer].map(room)) + ' ' + short(outer))
  // Placed with its item: up away from the player, who looks west here.
  const item = reg.find(i => i.name === 'gems:ruby_brick_stairs')
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z), at = { x: fx - 2, y: fy, z: fz }, spot = `${at.x} ${at.y} ${at.z}`
  await run('/clear')
  c.got.inventory_slot = []
  await run('/give BedPlug gems:ruby_brick_stairs 4', 600)
  const slot = item && (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === item.runtime_id).pop()
  if (!slot) { check('the stairs are given', false, short(c.got.inventory_slot)); return }
  c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
  await run(`/fill ${at.x - 1} ${fy} ${fz - 1} ${at.x + 1} ${fy + 1} ${fz + 1} minecraft:air`)
  await run(`/setblock ${at.x} ${fy - 1} ${at.z} minecraft:grass_block`)
  for (let i = 0; i < 4; i++) { input(c, eye, { yaw: 90, head_yaw: 90, pitch: 20 }); await sleep(50) }
  const ids = layer => (c.got.update_block || []).filter(p => p.position.x === at.x && p.position.y === at.y && p.position.z === at.z && p.layer === layer).map(p => p.block_runtime_id >>> 0)
  const id = (facing, half, shape) => blockHashStates('gems:ruby_brick_stairs', { 'flint:facing': facing, 'flint:half': half, 'flint:shape': shape })
  c.got.update_block = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: at.x, y: fy - 1, z: at.z }, face: 1, hotbar_slot: slot.slot, hand: 'main_hand',
      held_item: slot.item, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(500)
  const placed = ids(0), r = await run(`/execute if block ${spot} gems:ruby_brick_stairs[facing=west,half=bottom,shape=straight]`)
  check('stairs go up away from the Bedrock player who places them', placed.length >= 1 && placed.every(h => h === id('west', 'bottom', 'straight')) && r.some(t => t.includes('Test passed')), short(placed) + ' ' + short(r))
  c.got.update_block = []
  await run(`/setblock ${at.x - 1} ${at.y} ${at.z} minecraft:oak_stairs[facing=south,half=bottom]`, 500)
  const corner = ids(0)
  check('and make a corner with vanilla\'s, under that state\'s own id', corner.length >= 1 && corner[corner.length - 1] === id('west', 'bottom', 'outer_left'), short(corner))
  await run(`/setblock ${at.x - 1} ${at.y} ${at.z} minecraft:air`)
  c.got.update_block = []
  await run(`/setblock ${spot} gems:ruby_brick_slab[type=top,waterlogged=true]`, 500)
  const top = ids(0), water = ids(1)
  c.got.update_block = []
  await run(`/setblock ${spot} gems:ruby_brick_slab[type=double]`, 500)
  const both = ids(0)
  check('a slab has an id for each half and for both, and water beside it', top.length >= 1 && top.pop() === blockHashState('gems:ruby_brick_slab', 'flint:type', 'top') && water.length >= 1 && water.pop() !== blockHash('minecraft:air') &&
    both.length >= 1 && both.pop() === blockHashState('gems:ruby_brick_slab', 'flint:type', 'double'), short([top, water, both]))
  await run(`/setblock ${spot} minecraft:air`)
  await run('/clear')
}

// A door, a trapdoor and a fence gate of a plugin (API 0.52): vanilla's properties but for the
// redstone power, which is not to be seen, and used as vanilla's are.
async function gemDoors(c, run, eye, defs, files, reg, rid) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const of = n => { const d = defs.find(b => b.name === n); return d ? plain(d.state) : {} }
  const all = ['gems:ruby_door', 'gems:ruby_trapdoor', 'gems:ruby_gate'].map(of), [door, hatch, gate] = all
  const names = b => (b.properties || []).map(p => p.name.replace('flint:', '')).join()
  check('doors, trapdoors and gates have the properties one can see', names(door) === 'facing,half,hinge,open' && names(hatch) === 'facing,half,open' && names(gate) === 'facing,in_wall,open' &&
    all.map(b => b.permutations.length).join() === '10,6,6', short(all.map(names)) + ' ' + short(all.map(b => (b.permutations || []).length)))
  if (!door.permutations || !gate.permutations) return
  // Each way it faces turns it, and each other look has a geometry and boxes.
  const made = new Set()
  for (const f of Object.keys(files).filter(f => f.startsWith('models/blocks/') && f.endsWith('.json'))) for (const g of JSON.parse(files[f])['minecraft:geometry']) made.add(g.description.identifier)
  const looks = all.flatMap(b => [b.components, ...b.permutations.map(p => p.components)]).map(p => p['minecraft:geometry']).filter(Boolean).map(g => g.identifier)
  const turns = all.map(b => b.permutations.filter(p => p.components['minecraft:transformation']).map(p => p.components['minecraft:transformation'].RY).sort().join(''))
  const box = (b, part) => { const p = b.permutations.find(p => part.every(x => p.condition.includes(x))); return p && p.components['minecraft:collision_box'] }
  const shut = gate.components['minecraft:collision_box'], open = box(gate, ["'flint:in_wall') == 'false'", "'flint:open') == 'true'"])
  check('each look has a geometry the pack has, and a shut gate is too high to jump over', new Set(looks).size === 16 && looks.every(n => made.has(n)) && turns.join() === '123,123,123' &&
    shut.boxes.length === 1 && shut.boxes[0].maxY === 24 && !!open && !open.enabled && open.boxes.length === 0, short([...new Set(looks)]) + ' ' + short(turns) + ' ' + short(shut) + ' ' + short(open))
  const heard = JSON.parse(files['blocks.json'] || '{}')
  check('they have the sounds of vanilla\'s that open like them', ['ruby_door', 'ruby_trapdoor', 'ruby_gate'].map(n => (heard['gems:' + n] || {}).sound).join() === 'copper,iron,wood', short(heard))

  // The player looks west: a door is placed facing that way, and a click opens both halves.
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z), at = { x: fx - 2, y: fy, z: fz }, up = { ...at, y: fy + 1 }, spot = `${at.x} ${at.y} ${at.z}`
  const area = `/fill ${at.x - 1} ${fy} ${fz - 1} ${at.x + 1} ${fy + 2} ${fz + 1} minecraft:air`
  await run('/clear')
  await run(area)
  await run(`/setblock ${at.x} ${fy - 1} ${at.z} minecraft:grass_block`)
  const give = async name => {
    const item = reg.find(i => i.name === name)
    c.got.inventory_slot = []
    await run(`/give BedPlug ${name} 4`, 600)
    return item && (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === item.runtime_id).pop()
  }
  const hold = async slot => {
    c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
    for (let i = 0; i < 4; i++) { input(c, eye, { yaw: 90, head_yaw: 90, pitch: 20 }); await sleep(50) }
  }
  const click = async (slot, pos, face) => {
    c.got.update_block = []; c.got.level_sound_event = []
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: pos, face, hotbar_slot: slot.slot, hand: 'main_hand',
        held_item: slot.item, player_pos: eye, click_pos: { x: 0.5, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(500)
  }
  const ids = pos => (c.got.update_block || []).filter(p => p.position.x === pos.x && p.position.y === pos.y && p.position.z === pos.z && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  const sounds = () => (c.got.level_sound_event || []).map(p => [String(p.sound_id), p.extra_data])
  const id = (name, s) => blockHashStates('gems:' + name, Object.fromEntries(Object.entries(s).map(([k, v]) => ['flint:' + k, v])))
  const says = async (pos, state) => (await run(`/execute if block ${pos.x} ${pos.y} ${pos.z} ${state}`)).some(t => t.includes('Test passed'))
  const last = l => l[l.length - 1]
  let slot = await give('gems:ruby_door')
  if (!slot) { check('the door is given', false, short(c.got.inventory_slot)); return }
  await hold(slot)
  await click(slot, { ...at, y: fy - 1 }, 1)
  let two = [ids(at), ids(up)]
  const hinge = await says(at, 'gems:ruby_door[hinge=left]') ? 'left' : 'right'
  const halves = open => ['lower', 'upper'].map(half => id('ruby_door', { facing: 'west', half, hinge, open }))
  check('a Bedrock player places a door in two blocks', two.every(l => l.length >= 1) && short(two.map(last)) === short(halves('false')) && await says(up, 'gems:ruby_door[facing=west,half=upper]'), short(two) + ' ' + short(halves('false')))
  // With the doors in the hand: the game takes the click for placing one more beside it, and
  // has to be told what is there.
  const east = { ...up, x: up.x + 1 }
  await click(slot, up, 5)
  two = [ids(at), ids(up)]
  let rang = sounds()
  check('a click on the upper half opens both, with the sound of a door', short(two.map(last)) === short(halves('true')) && rang.some(s => /door/i.test(s[0]) && /open/i.test(s[0]) && halves('false').concat(halves('true')).includes(s[1] >>> 0)), short(two) + ' ' + short(rang))
  check('and the game is told that nothing was placed beside it', last(ids(east)) === blockHash('minecraft:air') >>> 0, short(ids(east)))
  await run(area)

  // Redstone alone opens the trapdoor, and a gate opens away from the player.
  slot = await give('gems:ruby_trapdoor')
  await run(`/setblock ${spot} gems:ruby_trapdoor[facing=east,half=bottom]`, 400)
  if (slot) await hold(slot)
  if (slot) await click(slot, at, 1)
  const still = await says(at, 'gems:ruby_trapdoor[open=false]')
  c.got.update_block = []; c.got.level_sound_event = []
  await run(`/setblock ${at.x} ${fy} ${fz + 1} minecraft:redstone_block`, 500)
  const opened = ids(at); rang = sounds()
  check('a trapdoor of the kind only redstone opens does not open by hand', !!slot && still && last(opened) === id('ruby_trapdoor', { facing: 'east', half: 'bottom', open: 'true' }) && rang.some(s => /trapdoor/i.test(s[0]) && /open/i.test(s[0])),
    still + ' ' + short(opened) + ' ' + short(rang))
  await run(area)
  slot = await give('gems:ruby_gate')
  await run(`/setblock ${spot} gems:ruby_gate[facing=east]`, 400)
  if (slot) await hold(slot)
  if (slot) await click(slot, at, 5)
  rang = sounds()
  check('a gate opens away from the Bedrock player', last(ids(at)) === id('ruby_gate', { facing: 'west', in_wall: 'false', open: 'true' }) && rang.some(s => /gate/i.test(s[0]) && /open/i.test(s[0])), short(ids(at)) + ' ' + short(rang))
  await run(area)
  await run('/clear')
}

// A fence, a wall and a pane of a plugin (API 0.54): one geometry each, whose parts say in which
// states they are seen, and boxes for each way to go on. The server says what joins what.
async function gemFences(c, run, eye, defs, files, reg, rid) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const of = n => { const d = defs.find(b => b.name === n); return d ? plain(d.state) : {} }
  const all = ['gems:ruby_fence', 'gems:ruby_brick_wall', 'gems:ruby_pane'].map(of)
  const props = b => (b.properties || []).map(p => [p.name.replace('flint:', ''), p.enum])
  check('fences, walls and panes have the properties one can see', all.map(b => props(b).map(p => p[0] + ':' + p[1].join('/')).join()).join(' ') ===
    'east:false/true,north:false/true,south:false/true,west:false/true east:none/low/tall,north:none/low/tall,south:none/low/tall,up:true/false,west:none/low/tall east:false/true,north:false/true,south:false/true,west:false/true',
    short(all.map(props)))
  if (all.some(b => !b.permutations || !b.components)) return
  // As the game does: the parts and the boxes in every state, by the conditions that were sent.
  const made = {}
  for (const f of Object.keys(files).filter(f => f.startsWith('models/blocks/') && f.endsWith('.json'))) for (const g of JSON.parse(files[f])['minecraft:geometry']) made[g.description.identifier] = g.bones
  const holds = (cond, state) => { // comparisons joined by && and ||, the latter in brackets
    const one = t => { const m = /^\(*query\.block_state\('flint:(\w+)'\) == '(\w+)'\)*$/.exec(t.trim()); if (!m) throw new Error('condition ' + t); return state[m[1]] === m[2] }
    return cond.split('&&').every(t => t.split('||').some(one))
  }
  const states = b => props(b).reduce((l, [name, values]) => l.flatMap(s => values.map(v => ({ ...s, [name]: v }))), [{}])
  const wrong = [], counts = []
  for (const b of all) {
    const g = b.components['minecraft:geometry'], bones = made[g.identifier] || [], seen = g.bone_visibility || {}
    if (!bones.length || Object.keys(seen).some(n => !bones.some(o => o.name === n))) wrong.push(['geometry', g])
    counts.push([bones.length, b.permutations.length])
    for (const s of states(b)) {
      const parts = bones.map(o => o.name).filter(n => seen[n] === undefined || holds(seen[n], s))
      const want = ['north', 'east', 'south', 'west'].flatMap(side => s[side] === 'true' ? [side] : s[side] === 'false' ? (bones.some(o => o.name === 'no_' + side) ? ['no_' + side] : []) : s[side] === 'none' ? [] : [side + '_' + s[side]])
      if (s.up !== 'false') want.push('post')
      const mine = b.permutations.filter(p => holds(p.condition, s)), box = (mine[0] || b).components['minecraft:collision_box'], boxes = box.boxes
      // (The x axis of the boxes is the world's.)
      const joins = [boxes.some(o => o.minZ === 0), boxes.some(o => o.maxX === 16), boxes.some(o => o.maxZ === 16), boxes.some(o => o.minX === 0)]
      const on = ['north', 'east', 'south', 'west'].map(side => !['false', 'none'].includes(s[side]))
      const high = on.some(x => x) && b !== all[2] ? 24 : 16
      if (short(parts.sort()) !== short(want.sort()) || mine.length !== (on.some(x => x) ? 1 : 0) || short(joins) !== short(on) || boxes.some(o => o.maxY !== high)) wrong.push([s, parts, mine.length, boxes])
    }
  }
  check('in each state one sees the parts vanilla\'s has and walks against them', !wrong.length && short(counts) === short([[5, 15], [9, 15], [9, 15]]), wrong.length + ' ' + short(counts) + ' ' + short(wrong.slice(0, 2)))
  const looks = all.map(b => [(b.components['minecraft:item_visual'] || { geometryDescription: {} }).geometryDescription.identifier, (b.components['minecraft:connection_rule'] || {}).accepts_connections_from])
  check('a fence and a wall look like themselves in the hand, and the game\'s fences join the fence', short(looks) === short([['geometry.flint_fenceitem', 'only_fences'], ['geometry.flint_wallitem', undefined], [undefined, undefined]]) &&
    ['geometry.flint_fenceitem', 'geometry.flint_wallitem'].every(n => made[n]) && reg.some(i => i.name === 'gems:ruby_pane'), short(looks))

  // Placed with its item beside a fence of oak, which it joins. A stone joins it too.
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z), at = { x: fx - 2, y: fy, z: fz }, spot = `${at.x} ${fy} ${at.z}`
  const area = `/fill ${at.x - 1} ${fy} ${fz - 1} ${at.x + 1} ${fy + 2} ${fz + 1} minecraft:air`
  await run('/clear')
  await run(area)
  await run(`/setblock ${at.x} ${fy - 1} ${at.z} minecraft:grass_block`)
  await run(`/setblock ${at.x} ${fy} ${fz - 1} minecraft:oak_fence`)
  const item = reg.find(i => i.name === 'gems:ruby_fence')
  c.got.inventory_slot = []
  await run('/give BedPlug gems:ruby_fence 4', 600)
  const slot = item && (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === item.runtime_id).pop()
  if (!slot) { check('the fence is given', false, short(c.got.inventory_slot)); return }
  c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
  for (let i = 0; i < 4; i++) { input(c, eye, { yaw: 90, head_yaw: 90, pitch: 20 }); await sleep(50) }
  c.got.update_block = []; c.got.level_sound_event = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { ...at, y: fy - 1 }, face: 1, hotbar_slot: slot.slot, hand: 'main_hand',
      held_item: slot.item, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(500)
  const told = () => { const l = (c.got.update_block || []).filter(p => p.position.x === at.x && p.position.y === fy && p.position.z === at.z && p.layer === 0).map(p => p.block_runtime_id >>> 0); return l[l.length - 1] }
  const id = (name, s) => blockHashStates('gems:' + name, Object.fromEntries(Object.entries(s).map(([k, v]) => ['flint:' + k, v])))
  const none = { east: 'false', north: 'false', south: 'false', west: 'false' }
  let got = told(), want = id('ruby_fence', { ...none, north: 'true' })
  const placed = (c.got.level_sound_event || []).filter(p => /place/i.test(String(p.sound_id)))
  check('a Bedrock player places a fence, which joins the fence beside it', got === want && (await run(`/execute if block ${at.x} ${fy} ${fz - 1} minecraft:oak_fence[south=true]`)).some(t => t.includes('Test passed')), got + ' ' + want + ' ' + short(placed.map(p => p.extra_data)))
  c.got.update_block = []
  await run(`/setblock ${at.x} ${fy} ${fz + 1} minecraft:stone`, 400)
  got = told(); want = id('ruby_fence', { ...none, north: 'true', south: 'true' })
  check('and is told when a block is put beside it', got === want, got + ' ' + want)
  // A wall between the two stands lower than what lies on it, and has a post at a turn.
  await run(`/setblock ${at.x} ${fy} ${fz - 1} minecraft:stone`)
  c.got.update_block = []
  await run(`/setblock ${spot} gems:ruby_brick_wall`, 400)
  got = told(); want = id('ruby_brick_wall', { east: 'none', north: 'low', south: 'low', up: 'false', west: 'none' })
  c.got.update_block = []
  await run(`/setblock ${at.x} ${fy + 1} ${at.z} minecraft:stone`, 400)
  const tall = told(), wantTall = id('ruby_brick_wall', { east: 'none', north: 'tall', south: 'tall', up: 'false', west: 'none' })
  check('a wall goes on to both sides without a post, and is tall under a block', got === want && tall === wantTall, short([got, want, tall, wantTall]))
  c.got.update_block = []
  await run(`/setblock ${spot} gems:ruby_pane`, 400)
  got = told(); want = id('ruby_pane', { ...none, north: 'true', south: 'true' })
  check('a pane joins full blocks', got === want, got + ' ' + want)
  await run(area)
  await run('/kill @e[type=item]')
  await run('/clear')
}

// What lies flat (API 0.57): a rug, a pressure plate and two rails. How each state looks and lies is
// worked out from the definitions and the pack as the game does, and held to what the state says.
async function gemFlat(c, run, eye, defs, files, reg, rid) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const names = ['ruby_rug', 'ruby_plate', 'ruby_rail', 'ruby_booster']
  const all = names.map(n => { const d = defs.find(b => b.name === 'gems:' + n); return d ? plain(d.state) : {} })
  if (all.some(b => !b.permutations || !b.components)) { check('what lies flat is defined', false, short(all)); return }
  const made = {}
  for (const f of Object.keys(files).filter(f => f.startsWith('models/blocks/') && f.endsWith('.json'))) for (const g of JSON.parse(files[f])['minecraft:geometry']) made[g.description.identifier] = g.bones
  const props = b => (b.properties || []).map(p => [p.name.replace('flint:', ''), p.enum])
  const states = b => props(b).reduce((l, [name, values]) => l.flatMap(s => values.map(v => ({ ...s, [name]: v }))), [{}])
  const holds = (cond, state) => { const m = /^query\.block_state\('flint:(\w+)'\) == '(\w+)'$/.exec(cond); if (!m) throw new Error('condition ' + cond); return state[m[1]] === m[2] }
  // Where the four corners of a sheet of a geometry are, by its turn, in pixels of the block.
  const corners = (g, ry) => {
    const { origin: o, size: s, pivot, rotation } = made[g][0].cubes[0]
    // (A geometry is seen from the other side: its x axis is the world's turned round.)
    return [[0, 0], [1, 0], [0, 1], [1, 1]].map(([a, b]) => {
      let [x, y, z] = [-(o[0] + a * s[0]), o[1] + s[1], o[2] + b * s[2]]
      if (rotation) {
        const r = -rotation[0] * Math.PI / 180, [py, pz] = [y - pivot[1], z - pivot[2]]
        y = pivot[1] + py * Math.cos(r) - pz * Math.sin(r); z = pivot[2] + py * Math.sin(r) + pz * Math.cos(r)
      }
      for (let i = 0; i < ry; i++) [x, z] = [z, -x]
      return [x, y, z].map(v => Math.round(v * 10) / 10)
    })
  }
  const wrong = [], seen = []
  for (const [i, b] of all.entries()) for (const s of states(b)) {
    const parts = [b.components, ...b.permutations.filter(p => holds(p.condition, s)).map(p => p.components)]
    const last = k => parts.map(p => p[k]).filter(v => v !== undefined).pop()
    const g = last('minecraft:geometry').identifier, ry = (last('minecraft:transformation') || { RY: 0 }).RY, at = corners(g, ry)
    const picture = last('minecraft:material_instances').materials['*'].texture, box = last('minecraft:selection_box').size
    const [up, bend] = [/^ascending_(\w+)$/.exec(s.shape || ''), /^(north|south)_(east|west)$/.test(s.shape || '')]
    const high = { north: p => p[2] === -8, south: p => p[2] === 8, east: p => p[0] === 8, west: p => p[0] === -8 }
    const heights = at.map(p => i === 0 ? 1 : i === 1 ? (s.powered === 'true' ? 0.5 : 1) : up && high[up[1]](p) ? 17 : 1)
    const other = i === 3 || i === 1 ? s.powered === 'true' : bend
    if (short(at.map(p => p[1])) !== short(heights) || picture !== 'flint_gems_' + names[i] + (other ? '_top' : '') || last('minecraft:collision_box').enabled !== 0 ||
      box[1] !== (up ? 8 : i > 1 ? 2 : heights[0])) wrong.push([names[i], s, g, ry, at, picture, box])
    seen.push(i)
  }
  const counts = names.map((_, i) => seen.filter(k => k === i).length)
  check('what lies flat looks and lies as each of its states says, and nobody bumps into it', !wrong.length && short(counts) === short([4, 2, 10, 12]), wrong.length + ' ' + short(counts) + ' ' + short(wrong.slice(0, 2)))
  // A corner's picture goes from the south to the east and is turned from there; a straight one lies north to south.
  const turns = Object.fromEntries(states(all[2]).map(s => [s.shape, (all[2].permutations.filter(p => holds(p.condition, s)).map(p => p.components['minecraft:transformation']).filter(Boolean).pop() || { RY: 0 }).RY]))
  check('rails are turned the way they go', short([turns.north_south, turns.east_west, turns.south_east, turns.south_west, turns.north_west, turns.north_east]) === short([0, 3, 0, 3, 2, 1]), short(turns))
  check('a rail is a flat picture in the hand', reg.some(i => i.name === 'gems:ruby_rail') && reg.some(i => i.name === 'gems:ruby_plate'), '')

  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z), at = { x: fx - 2, y: fy, z: fz }, spot = `${at.x} ${fy} ${at.z}`
  const area = `/fill ${at.x - 1} ${fy} ${fz - 1} ${at.x + 1} ${fy + 2} ${fz + 1} minecraft:air`
  const id = (name, s) => blockHashStates('gems:' + name, Object.fromEntries(Object.entries(s).map(([k, v]) => ['flint:' + k, v])))
  const told = () => (c.got.update_block || []).filter(p => p.position.x === at.x && p.position.y === fy && p.position.z === at.z && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  // A rail laid beside one of vanilla's goes on to it.
  await run('/clear'); await run(area)
  await run(`/setblock ${at.x} ${fy - 1} ${at.z} minecraft:grass_block`)
  await run(`/setblock ${at.x + 1} ${fy} ${at.z} minecraft:rail`)
  const item = reg.find(i => i.name === 'gems:ruby_rail')
  c.got.inventory_slot = []
  await run('/give BedPlug gems:ruby_rail 4', 600)
  const slot = item && (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === item.runtime_id).pop()
  if (!slot) { check('the rail is given', false, short(c.got.inventory_slot)); return }
  c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
  for (let i = 0; i < 4; i++) { input(c, eye, { yaw: 90, head_yaw: 90, pitch: 20 }); await sleep(50) }
  c.got.update_block = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { ...at, y: fy - 1 }, face: 1, hotbar_slot: slot.slot, hand: 'main_hand',
      held_item: slot.item, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(500)
  let got = told()
  check('a Bedrock player lays a rail, which goes on to vanilla\'s', got[got.length - 1] === id('ruby_rail', { shape: 'east_west' }) &&
    (await run(`/execute if block ${at.x + 1} ${fy} ${at.z} minecraft:rail[shape=east_west]`)).some(t => t.includes('Test passed')), short([got, id('ruby_rail', { shape: 'east_west' })]))
  // One in water has the water on the second layer, as vanilla's rails.
  await run(`/setblock ${spot} minecraft:air`)
  c.got.update_block = []
  await run(`/setblock ${spot} gems:ruby_booster[shape=north_south,waterlogged=true]`, 400)
  got = told()
  const wet = (c.got.update_block || []).filter(p => p.position.x === at.x && p.position.y === fy && p.layer === 1)
  check('one in water has its water in the other layer', got[got.length - 1] === id('ruby_booster', { powered: 'false', shape: 'east_west' }) && wet.length === 1, short([got, wet]))
  // The plate goes down under who carries a ruby, and says no to a pig.
  await run(area)
  await run(`/setblock ${spot} gems:ruby_plate`, 300)
  c.got.update_block = []
  await run(`/summon minecraft:pig ${at.x}.5 ${fy} ${at.z}.5 {NoAI:1b,Tags:["flat"]}`, 700)
  const pig = told()
  await run('/kill @e[tag=flat]', 200)
  check('the plate stays up under a pig', !pig.length, short(pig))
  await run(`/setblock ${spot} minecraft:light_weighted_pressure_plate`, 300)
  c.got.update_block = []
  await run(`/setblock ${spot} gems:ruby_plate[powered=true]`, 300)
  got = told()
  check('and is drawn as pressed when it is', got[0] === id('ruby_plate', { powered: 'true' }), short([got, id('ruby_plate', { powered: 'true' })]))
  await run(area); await run('/kill @e[type=item]'); await run('/clear')
}

async function gemTurns(c, run, eye, defs, reg, rid) {
  const full = v => JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)
  const def = n => { const d = defs.find(b => b.name === n); return d ? full(d.state) : '' }
  const cutter = def('gems:gem_cutter'), pillar = def('gems:ruby_pillar')
  check('a block that turns has a property of its own and a turn for each way in StartGame',
    cutter.includes('"flint:facing"') && cutter.includes("query.block_state('flint:facing') == 'east'") && cutter.includes('"minecraft:transformation"') &&
    cutter.includes('"flint_gems_gem_cutter_front"') && pillar.includes('"flint:axis"') && pillar.includes("query.block_state('flint:axis') == 'x'"), short(cutter.slice(0, 800)))
  const item = reg.find(i => i.name === 'gems:gem_cutter')
  if (!item) { check('the gem cutter has an item', false, ''); return }
  await run('/clear')
  c.got.inventory_slot = []
  await run('/give BedPlug gems:gem_cutter 4', 600)
  const slot = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === item.runtime_id).pop()
  if (!slot) { check('the gem cutter is given', false, short(c.got.inventory_slot)); return }
  c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const spot = { x: fx + 2, y: fy, z: fz }
  await run(`/fill ${fx + 1} ${fy} ${fz - 1} ${fx + 3} ${fy + 1} ${fz + 1} minecraft:air`)
  await run(`/setblock ${spot.x} ${fy - 1} ${spot.z} minecraft:grass_block`)
  // Looking west (yaw 90): its front faces east, back at the player.
  for (let i = 0; i < 4; i++) { input(c, eye, { yaw: 90, head_yaw: 90, pitch: 20 }); await sleep(50) }
  c.got.update_block = []; c.got.add_entity = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: spot.x, y: fy - 1, z: spot.z }, face: 1, hotbar_slot: slot.slot, hand: 'main_hand',
      held_item: slot.item, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(500)
  // The plugin puts a cog on the cutter's front (east), its axle lying east-west.
  const cog = (c.got.add_entity || []).find(p => p.entity_type === 'gems:cog')
  check('a placed gem cutter gets a cog on its front, which a Bedrock player sees',
    cog && Math.abs(cog.position.x - (spot.x + 1.0625)) < 1e-4 && Math.abs(cog.position.y - spot.y) < 1e-4 && Math.abs(cog.position.z - (spot.z + 0.5)) < 1e-4 &&
    JSON.stringify(['phase', 'pose_x', 'pose_y', 'spin'].map(n => propOf(cog, n))) === '[0,90,90,0]', short(cog && { position: cog.position, properties: cog.properties }) + ' spot ' + short(spot))
  const sent = (c.got.update_block || []).filter(p => p.position.x === spot.x && p.position.y === spot.y && p.position.z === spot.z && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  const want = blockHashState('gems:gem_cutter', 'flint:facing', 'east')
  const r = await run(`/execute if block ${spot.x} ${spot.y} ${spot.z} gems:gem_cutter[facing=east]`)
  check('a block that turns faces the Bedrock player who places it, and is sent under that way\'s own id', sent.length >= 1 && sent.every(h => h === want) && r.some(t => t.includes('Test passed')),
    short(sent) + ' want ' + want + ' ' + short(r))

  // Redstone: powered from above, the cutter cuts a ruby out in front of it, and its own
  // signal lights the lamp behind it, which the Bedrock player is sent.
  const lamp = { x: spot.x - 1, y: fy, z: spot.z }
  const at = p => (c.got.update_block || []).filter(u => u.position.x === p.x && u.position.y === p.y && u.position.z === p.z && u.layer === 0).map(u => u.block_runtime_id >>> 0)
  await run(`/setblock ${spot.x} ${spot.y} ${spot.z} gems:gem_cutter[facing=east]`)
  await run(`/setblock ${lamp.x} ${lamp.y} ${lamp.z} minecraft:redstone_lamp`)
  c.got.update_block = []; c.got.add_item_entity = []; c.got.set_entity_data = []
  await run(`/setblock ${spot.x} ${fy + 1} ${spot.z} minecraft:redstone_block`, 600)
  const spins = () => (c.got.set_entity_data || []).filter(p => cog && p.runtime_entity_id === cog.runtime_id).map(p => propOf(p, 'spin')).filter(v => v !== undefined)
  const lit = at(lamp)
  const ruby = (reg.find(i => i.name === 'gems:ruby') || {}).runtime_id
  const cut = (c.got.add_item_entity || []).filter(p => p.item && p.item.network_id === ruby && Math.floor(p.position.x) === spot.x + 1)
  const spun = spins()
  c.got.update_block = []
  await sleep(1500)
  const off = at(lamp)
  check('while it cuts, its cog spins on Bedrock, and stops after', spun.includes(18) && spins().slice(-1)[0] === 0, short(spins()))
  check('a powered gem cutter cuts a ruby the Bedrock player sees, and its signal lights a lamp for a second',
    lit.includes(blockHash('minecraft:lit_redstone_lamp')) && cut.length === 1 && off.includes(blockHash('minecraft:redstone_lamp')), short(lit) + ' ' + short(off) + ' ' + short(cut))
  await run(`/setblock ${spot.x} ${fy + 1} ${spot.z} minecraft:air`)
  await run(`/setblock ${lamp.x} ${lamp.y} ${lamp.z} minecraft:air`)
  await run('/kill @e[type=item]')
  await run(`/setblock ${spot.x} ${spot.y} ${spot.z} minecraft:air`)
  await run('/kill @e[type=item_display]')
  for (let i = 0; i < 3; i++) { input(c, eye); await sleep(50) }
  await run('/clear')
}

async function shop(c, run) {
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const idOf = name => (reg.find(i => i.name === name) || {}).runtime_id
  const nameOf = it => { try { return it.extra.nbt.nbt.value.display.value.Name.value } catch (e) { return undefined } }
  const air = blockHash('minecraft:air') | 0 // as update_block carries it: signed
  const same = (a, x, y, z) => a && a.x === x && a.y === y && a.z === z
  const clear = () => { for (const k of ['update_block', 'block_entity_data', 'container_open', 'container_close', 'inventory_content', 'inventory_slot', 'item_stack_response', 'network_stack_latency']) c.got[k] = [] }
  let nextReq = -101
  const request = async (actions, ms) => {
    const id = nextReq; nextReq -= 2
    c.got.text = []; c.got.item_stack_response = []; c.got.inventory_slot = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
    await sleep(ms || 500)
    const resp = (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id)
    return { status: resp && resp.status, said: (c.got.text || []).map(t => t.message), slots: (c.got.inventory_slot || []).map(p => [p.window_id, p.slot, nameOf(p.item)]) }
  }
  await run('/gamemode creative'); await run('/clear')
  await run('/tp BedPlug 8.5 -60 8.5', 600)

  // The chest comes first, and the screen waits for the client's answer.
  c.mute = true
  clear()
  await run('/shop', 400)
  // The chest itself, and the spot's second layer said to be empty (no water in the chest).
  const blocks = (c.got.update_block || []).filter(p => same(p.position, 8, -58, 8) && p.layer === 0)
  const dry = (c.got.update_block || []).some(p => same(p.position, 8, -58, 8) && p.layer === 1 && p.block_runtime_id === air)
  const actor = ((c.got.block_entity_data || []).find(p => same(p.position, 8, -58, 8)) || {}).nbt
  const tags = actor ? actor.value : {}
  const asked = (c.got.network_stack_latency || []).filter(p => p.needs_response)
  check('/shop shows this player a chest above the head with the menu\'s title', blocks.length === 1 && blocks[0].block_runtime_id !== air && dry && tags.id && tags.id.value === 'Chest'
    && tags.CustomName && tags.CustomName.value === '§8Shop' && !tags.pairx && asked.length >= 1 && !(c.got.container_open || []).length,
    short(c.got.update_block) + ' ' + short(actor) + ' probes ' + asked.length + ' opened ' + (c.got.container_open || []).length)
  c.mute = false; c.owed = []
  for (const p of asked) c.queue('network_stack_latency', { timestamp: p.timestamp, needs_response: 0 })
  await sleep(400)
  const open = (c.got.container_open || [])[0] || {}
  const content = (c.got.inventory_content || []).find(p => p.window_id === open.window_id) || { input: [] }
  const at = i => { const it = content.input[i] || {}; return [it.network_id, it.count, nameOf(it)] }
  const pane = idOf('minecraft:gray_stained_glass_pane')
  check('the screen opens on that chest once the client has answered, with the plugin\'s items', open.window_type === 'container' && same(open.coordinates, 8, -58, 8)
    && content.input.length === 27 && short([at(11), at(13), at(15), at(26)]) === short([[idOf('minecraft:bread'), 1, '§eFree bread'], [idOf('minecraft:torch'), 1, '§eFree torches'], [idOf('minecraft:clock'), 1, '§bClicks: 0'], [idOf('minecraft:barrier'), 1, '§cClose']])
    && content.input.every((it, i) => [11, 13, 15, 26].includes(i) || it.network_id === pane),
    short(open) + ' ' + content.input.length + ' ' + short([at(11), at(13), at(15), at(26), at(0)]))
  const win = open.window_id
  const stackId = i => (content.input[i] || {}).stack_id || 0

  // Taking an item is refused and told to the plugin as a click.
  let r = await request([{ type_id: 'take', legacy_type_id: 0, count: 1, source: slot('container', 11, stackId(11)), destination: slot('cursor', 0, 0) }])
  let have = await run('/clear BedPlug minecraft:bread 0')
  check('a click is refused, reaches the plugin, and the plugin hands out the bread', r.status === 'error' && short(r.said) === short(['§aYou took 1 bread'])
    && r.slots.some(x => x[0] === win && x[1] === 15 && x[2] === '§bClicks: 1') && have.some(t => t.includes('1')), short(r) + ' ' + short(have))
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('container', 13, stackId(13)), destination: slot('hotbar', 5, 0) }])
  have = await run('/clear BedPlug minecraft:torch 0')
  check('an item sent straight to the inventory is a shift-click', r.status === 'error' && short(r.said) === short(['§aYou took 16 torches'])
    && r.slots.some(x => x[1] === 15 && x[2] === '§bClicks: 2') && have.some(t => t.includes('16')), short(r) + ' ' + short(have))
  r = await request([{ type_id: 'swap', legacy_type_id: 2, source: slot('hotbar', 0, 0), destination: slot('hotbar', 1, 0) }])
  check('the player\'s own items stay put while the menu is open', r.status === 'error' && !r.said.length && !r.slots.some(x => x[1] === 15), short(r))

  // The player closes it: the world's own block is back.
  clear(); c.got.text = []
  c.queue('container_close', { window_id: win, window_type: 'container', server: false })
  await sleep(500)
  const back = (c.got.update_block || []).filter(p => same(p.position, 8, -58, 8) && p.layer === 0).map(p => p.block_runtime_id)
  check('closing the menu tells the plugin and shows the real block again', short(back) === short([air]) && (c.got.container_close || []).length === 1
    && short((c.got.text || []).map(t => t.message)) === short(['§7Come again (2 clicks)']), short(back) + ' ' + short(c.got.container_close) + ' ' + short(c.got.text))

  // Six rows are two chests side by side that name each other; the plugin closes it.
  clear()
  await run('/shop 6', 500)
  const pair = [[8, 9], [9, 8]].map(([x, other]) => {
    const t = ((c.got.block_entity_data || []).find(p => same(p.position, x, -58, 8)) || { nbt: { value: {} } }).nbt.value
    return (c.got.update_block || []).some(p => same(p.position, x, -58, 8) && p.block_runtime_id !== air) && t.pairx && t.pairx.value === other && t.pairz && t.pairz.value === 8 && t.CustomName && t.CustomName.value === '§8Shop'
  })
  const open6 = (c.got.container_open || [])[0] || {}
  const content6 = (c.got.inventory_content || []).find(p => p.window_id === open6.window_id) || { input: [] }
  check('a menu of six rows opens on two chests that name each other', pair[0] && pair[1] && same(open6.coordinates, 8, -58, 8) && content6.input.length === 54
    && content6.input[53].network_id === idOf('minecraft:barrier'), short(pair) + ' ' + short(open6) + ' ' + content6.input.length + ' ' + short(c.got.block_entity_data))
  clear()
  r = await request([{ type_id: 'take', legacy_type_id: 0, count: 1, source: slot('container', 53, (content6.input[53] || {}).stack_id || 0), destination: slot('cursor', 0, 0) }])
  const shut = (c.got.container_close || []).map(p => [p.window_id, p.server])
  const back6 = (c.got.update_block || []).filter(p => p.position.y === -58 && p.position.z === 8 && p.layer === 0).map(p => [p.position.x, p.block_runtime_id])
  check('the plugin closes the menu: the server says so and both blocks are back', short(shut) === short([[open6.window_id, true]]) && short(back6.sort()) === short([[8, air], [9, air]])
    && r.said.includes('§7Come again (1 clicks)'), short(shut) + ' ' + short(back6) + ' ' + short(r))

  // A client that does not answer gets its screen after a second.
  c.mute = true
  clear()
  await run('/shop', 500)
  const early = (c.got.container_open || []).length
  await sleep(1100)
  const late = (c.got.container_open || [])[0] || {}
  check('a client that does not answer the probe gets the screen a second later', early === 0 && late.window_type === 'container' && (c.got.inventory_content || []).some(p => p.window_id === late.window_id && p.input.length === 27),
    early + ' ' + short(late))
  c.queue('container_close', { window_id: late.window_id, window_type: 'container', server: false })
  await sleep(300)
  // It was only slow: the answers come after all.
  c.mute = false
  for (const p of c.owed.splice(0)) c.queue('network_stack_latency', { timestamp: p.timestamp, needs_response: 0 })

  // A game that still has its chat up refuses the screen, with a close for no window.
  const refuse = () => c.queue('container_close', { window_id: -1, window_type: 'none', server: false })
  await sleep(300)
  clear(); c.got.text = []
  await run('/shop', 100)
  for (let i = 0; i < 20 && !(c.got.container_open || []).length; i++) await sleep(50)
  refuse()
  for (let i = 0; i < 20 && c.got.container_open.length < 2; i++) await sleep(50)
  refuse()
  await sleep(800)
  const opens = c.got.container_open || []
  const last = opens[2] || {}
  const full = (c.got.inventory_content || []).filter(p => p.window_id === last.window_id && p.input.length === 27).length
  check('a menu the game refuses while the chat is up is shown again, and the plugin hears nothing of it', opens.length === 3 && new Set(opens.map(o => o.window_id)).size === 1 && full === 3
    && !(c.got.container_close || []).length && !(c.got.text || []).some(t => t.message.includes('Come again')), opens.length + ' ' + full + ' ' + short(c.got.container_close) + ' ' + short(c.got.text))

  // A menu in place of a menu: the game takes the new one when it has answered the close of
  // the old one, and that answer does not close the new one.
  clear()
  await run('/shop 6', 200)
  const before = (c.got.container_open || []).length
  c.queue('container_close', { window_id: last.window_id, window_type: 'container', server: false })
  await sleep(300)
  const next = (c.got.container_open || [])[0] || {}
  r = await request([{ type_id: 'take', legacy_type_id: 0, count: 1, source: slot('container', 11, 0), destination: slot('cursor', 0, 0) }])
  check('a menu in place of another waits for the game to be done with the first', before === 0 && next.window_id !== undefined && next.window_id !== last.window_id && !(c.got.container_close || []).some(p => p.window_id === next.window_id),
    before + ' ' + short(next) + ' ' + short(c.got.container_close))

  // A form in place of a menu: the game shows none while a chest is open, so the menu closes
  // first and the form comes when the game has answered that.
  clear(); c.got.text = []; c.got.modal_form_request = []
  await run('/kits', 200)
  const gone = (c.got.container_close || []).map(p => [p.window_id, p.server])
  const soon = (c.got.modal_form_request || []).length
  const told = (c.got.text || []).some(t => t.message.includes('Come again'))
  c.queue('container_close', { window_id: next.window_id, window_type: 'container', server: false })
  await sleep(200)
  const form = (c.got.modal_form_request || [])[0] || {}
  check('a form closes the menu, which the plugin hears, and comes when the game is done with it', short(gone) === short([[next.window_id, true]]) && told && soon === 0 && c.got.modal_form_request.length === 1,
    short(gone) + ' ' + told + ' ' + soon + ' ' + short(form))
  c.queue('modal_form_response', { form_id: form.form_id || 0, has_response_data: false, has_cancel_reason: true, cancel_reason: 'closed' })
  await sleep(300)
  // The same for a game that does not answer the close: the form is not lost.
  clear()
  await run('/shop', 600)
  const third = (c.got.container_open || [])[0] || {}
  c.got.modal_form_request = []
  await run('/kits', 1200)
  const alone = c.got.modal_form_request || []
  check('a form comes all the same when the game does not say that the menu is closed', third.window_id !== undefined && alone.length === 1, short(third) + ' ' + alone.length)
  c.queue('modal_form_response', { form_id: (alone[0] || {}).form_id || 0, has_response_data: false, has_cancel_reason: true, cancel_reason: 'closed' })
  await sleep(300)
}

// Item menus to put things into: a backpack, a workbench, a box whose items are the plugin's.
async function openMenus(c, run) {
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const idOf = name => (reg.find(i => i.name === name) || {}).runtime_id
  const nameOf = it => { try { return it.extra.nbt.nbt.value.display.value.Name.value } catch (e) { return undefined } }
  const [diamond, stone, sword, gold] = ['diamond', 'stone', 'iron_sword', 'gold_ingot'].map(n => idOf('minecraft:' + n))
  let nextReq = -701
  let win, box = [], bag = []
  // Every slot as the client knows it, from the packets that change one.
  const learn = () => {
    for (const p of c.got.inventory_slot || []) {
      const into = p.window_id === win ? box : p.window_id === 'inventory' ? bag : null
      if (into) into[p.slot] = p.item
    }
    c.got.inventory_slot = []
  }
  // The names of the chests a menu opens on: with pictures behind it they begin with marks.
  const names = () => (c.got.block_entity_data || []).map(p => (((p.nbt || {}).value || {}).CustomName || {}).value).filter(n => n)
  const show = async cmd => {
    c.got.container_open = []; c.got.inventory_content = []; c.got.block_entity_data = []; c.got.inventory_slot = []
    await run(cmd, 700)
    win = ((c.got.container_open || [])[0] || {}).window_id
    box = ((c.got.inventory_content || []).find(p => p.window_id === win) || { input: [] }).input.slice()
    learn()
  }
  const move = async (type, count, source, destination) => {
    const id = nextReq; nextReq -= 2
    c.got.item_stack_response = []; c.got.inventory_slot = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions: [{ type_id: type, legacy_type_id: type === 'take' ? 0 : 1, count, source, destination }], custom_names: [], cause: 'chat_public' }] })
    await sleep(400)
    learn()
    return (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id) || {}
  }
  const now = (r, container, i) => {
    const g = (r.containers || []).find(k => k.slot_type.container_id === container)
    return (g && g.slots.find(s => s.slot === i)) || {}
  }
  const close = async () => { c.queue('container_close', { window_id: win, window_type: 'container', server: false }); await sleep(400) }
  const look = i => [(box[i] || {}).network_id, (box[i] || {}).count, nameOf(box[i])]
  await noSlimes(run)
  await run('/gamemode survival'); await run('/clear')
  c.got.inventory_slot = []
  for (const [i, what] of ['diamond 5', 'stone 8', 'iron_sword', 'gold_ingot 9'].entries()) await run(`/item replace entity BedPlug hotbar.${i} with ${what}`, 250)
  learn()
  const held = i => (bag[i] || {}).stack_id || 0

  await show('/backpack')
  const first = box.filter(i => i.network_id).length
  let r = await move('place', 3, slot('hotbar', 0, held(0)), slot('container', 4, 0))
  await close()
  await show('/backpack')
  check('a Bedrock player puts diamonds into the backpack and finds them there again', first === 0 && r.status === 'ok' && now(r, 'container', 4).count === 3 && box.length === 27
    && short(look(4).slice(0, 2)) === short([diamond, 3]) && box.filter(i => i.network_id).length === 1, first + ' ' + short(r) + ' ' + short(look(4)))
  r = await move('take', 3, slot('container', 4, (box[4] || {}).stack_id || 0), slot('cursor', 0, 0))
  await close()
  const have = await run('/clear BedPlug minecraft:diamond 0')
  check('and takes them out again', r.status === 'ok' && have.some(t => t.includes('5')), short(r) + ' ' + short(have))

  await show('/gild')
  const bench = names()
  const no = await move('place', 8, slot('hotbar', 1, held(1)), slot('container', 11, 0))
  const pane = await move('take', 1, slot('container', 0, (box[0] || {}).stack_id || 0), slot('cursor', 0, 0))
  // (A quick move, as the game sends it: into the first free slot. It is told no, and the sword goes where it belongs.)
  const a = await move('place', 1, slot('hotbar', 2, held(2)), slot('container', 0, 0))
  const b = await move('place', 9, slot('hotbar', 3, held(3)), slot('container', 13, 0))
  await sleep(300); learn()
  const made = look(15)
  r = await move('take', 1, slot('container', 15, (box[15] || {}).stack_id || 0), slot('cursor', 0, 0))
  await sleep(200); learn()
  check('the gilding bench refuses stone and gives nothing that is not there, and makes a gilded sword for four ingots', short([no.status, pane.status, a.status, b.status, r.status]) === short(['error', 'error', 'error', 'ok', 'ok'])
    && short(made) === short([sword, 1, '§6Gilded iron sword']) && !look(11)[0] && short(look(13).slice(0, 2)) === short([gold, 5]),
    short([no.status, pane.status, a.status, b.status, r.status]) + ' ' + short(made) + ' ' + short(look(11)) + ' ' + short(look(13)))
  await close()
  check('the gilding bench has marks in its title for three rows and the picture behind them', short(bench) === short(['§k§r§k§r§l§3§k§r§k§r§0§0§rGilding bench']), short(bench))

  // Another shelf of the stall: the screen closes, and the same menu opens anew.
  await show('/market')
  const food = names(), foods = box.slice(9, 18).filter(i => i.network_id).length
  c.got.container_open = []; c.got.container_close = []; c.got.inventory_content = []; c.got.block_entity_data = []
  const old = win
  await move('take', 1, slot('container', 5, (box[5] || {}).stack_id || 0), slot('cursor', 0, 0))
  const shut = (c.got.container_close || []).map(p => p.window_id)
  c.queue('container_close', { window_id: old, window_type: 'container', server: false })
  await sleep(900)
  win = ((c.got.container_open || [])[0] || {}).window_id
  box = ((c.got.inventory_content || []).find(p => p.window_id === win) || { input: [] }).input.slice()
  const light = names(), lights = box.slice(9, 18).filter(i => i.network_id).length
  check('another shelf of the market is the same menu, opened anew with another title and picture', short(shut) === short([old]) && win !== old && win !== undefined && foods === 5 && lights === 4
    && short(food) === short(['§k§r§k§r§l§3§k§r§k§r§0§3§k§r§k§r§0§1§rMarket: Food']) && short(light) === short(['§k§r§k§r§l§3§k§r§k§r§0§3§k§r§k§r§0§2§rMarket: Light']),
    [short(shut), old, win, foods, lights, short(food), short(light)].join(' '))
  await close()

  await show('/donate')
  r = await move('place', 8, slot('hotbar', 1, held(1)), slot('container', 3, 0))
  const beyond = await move('place', 1, slot('container', 3, now(r, 'container', 3).item_stack_id || 0), slot('container', 12, 0))
  c.got.text = []
  await close()
  const thanks = (c.got.text || []).map(t => t.message)
  await show('/donations')
  // (A slot there always is, or the request cannot be written at all.)
  const found = box.findIndex(i => i.network_id === stone), there = Math.max(found, 0)
  const id = (box[there] || {}).stack_id || 0
  const part = await move('take', 2, slot('container', there, id), slot('cursor', 0, 0))
  const whole = await move('take', 8, slot('container', there, id), slot('cursor', 0, 0))
  check('a donation box of one row takes nothing in the rows below it, keeps what is in it, and gives it out whole', short([r.status, beyond.status, part.status, whole.status]) === short(['ok', 'error', 'error', 'ok'])
    && short(thanks) === short(['§aThank you for 8 items']) && found >= 0 && box.length === 54, short([r.status, beyond.status, part.status, whole.status]) + ' ' + short(thanks) + ' ' + found + ' ' + box.length)
  await close()
  await run('/clear'); await run('/gamemode creative')
  await run('/gamerule spawn_mobs false')
}

// The staff plugin: what a plugin does to one player, as Bedrock clients get it.
async function staff(c, run) {
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const idOf = name => (reg.find(i => i.name === name) || {}).runtime_id
  const air = blockHash('minecraft:air') | 0
  const clear = (...names) => { for (const k of names) c.got[k] = [] }
  let nextReq = -301
  const request = async actions => {
    const id = nextReq; nextReq -= 2
    c.got.item_stack_response = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
    await sleep(400)
    const resp = (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id)
    return resp && resp.status
  }
  const close = async (win, type) => { c.queue('container_close', { window_id: win, window_type: type, server: false }); await sleep(300) }
  const abilities = () => {
    const p = (c.got.update_abilities || []).pop()
    const l = p && p.abilities.find(a => a.type === 'base')
    return l && { may: !!l.enabled.may_fly, flying: !!l.enabled.flying, speed: Math.round(l.fly_speed * 1000) / 1000 }
  }
  await run('/tp BedPlug 8.5 -60 8.5', 500)
  await run('/clear')

  // Flying in survival, four times as fast as creative.
  await run('/gamemode survival', 500)
  clear('update_abilities')
  await run('/fly 4')
  const fast = abilities()
  await run('/fly')
  const no = abilities()
  check('/fly lets a survival player fly, at its speed, until it is taken back', short([fast, no]) === short([{ may: true, flying: true, speed: 0.2 }, { may: false, flying: false, speed: 0.2 }]), short([fast, no]))
  await run('/gamemode creative', 500)

  // A workstation nobody built: its block is shown to this player above their head.
  const kinds = {}
  for (const name of ['crafting', 'anvil', 'grindstone', 'cartography', 'loom', 'smithing', 'stonecutter']) {
    clear('container_open', 'update_block')
    await run('/bench ' + name, 600)
    const open = (c.got.container_open || [])[0]
    const shown = open && (c.got.update_block || []).some(p => p.layer === 0 && p.block_runtime_id !== air && short(p.position) === short(open.coordinates))
    clear('update_block')
    if (open) await close(open.window_id, open.window_type)
    const back = open && (c.got.update_block || []).some(p => p.layer === 0 && p.block_runtime_id === air && short(p.position) === short(open.coordinates))
    kinds[name] = [open && open.window_type, !!shown, !!back]
  }
  const types = { crafting: 'workbench', anvil: 'anvil', grindstone: 'grindstone', cartography: 'cartography', loom: 'loom', smithing: 'smithing_table', stonecutter: 'stonecutter' }
  check('/bench opens every workstation on a block only this player sees', Object.entries(types).every(([n, t]) => short(kinds[n]) === short([t, true, true])), short(kinds))

  // The trash: a chest that forgets.
  clear('container_open', 'inventory_slot')
  await run('/item replace entity BedPlug hotbar.0 with minecraft:apple 5', 400)
  const apple = (c.got.inventory_slot || []).map(p => p.item).filter(i => i && i.network_id === idOf('minecraft:apple')).pop() || {}
  await run('/trash', 600)
  const bin = (c.got.container_open || [])[0] || {}
  const put = await request([{ type_id: 'place', legacy_type_id: 1, count: 5, source: slot('hotbar', 0, apple.stack_id), destination: slot('container', 0, 0) }])
  await close(bin.window_id, 'container')
  let r = await run('/clear BedPlug minecraft:apple 0')
  check('/trash takes what is put into it', put === 'ok' && r.length === 1 && !r[0].includes('5'), put + ' ' + short(r) + ' ' + short(apple))

  // Somebody who is away: here the screen of a Bedrock player opens over what is in their file.
  if ((await run('/seen PlugLate')).some(t => t.includes(' ago, at '))) {
    clear('container_open', 'inventory_content')
    await run('/peek PlugLate look', 600)
    const over = (c.got.container_open || [])[0]
    const size = (c.got.inventory_content || []).filter(p => over && p.window_id === over.window_id).map(p => p.input.length).pop()
    if (over) await close(over.window_id, 'container')
    check('/peek opens the things of who is away on Bedrock', over && over.window_type === 'container' && size === 54, short([over, size]))
  }

  // A time and a weather of one's own.
  await run('/time set 1000')
  clear('set_time', 'level_event')
  await run('/sky 18000', 500)
  const night = (c.got.set_time || []).pop()
  await run('/sky thunder', 500)
  const storm = (c.got.level_event || []).map(p => p.event)
  clear('set_time', 'level_event')
  await run('/sky reset', 600)
  const day = (c.got.set_time || []).pop()
  const calm = (c.got.level_event || []).map(p => p.event)
  check('/sky gives this player a midnight and a storm of their own, then the world\'s', night && night.time % 24000 === 18000 && storm.includes('start_rain') && storm.includes('start_thunder')
    && day && day.time % 24000 >= 1000 && day.time % 24000 < 3000 && calm.includes('stop_rain') && calm.includes('stop_thunder'), short([night, storm, day, calm]))
  r = await run('/far')
  check('/far knows a Bedrock player\'s ping', r.length === 1 && /^\d+ ms$/.test(r[0]), short(r))

  // A second player: hidden, shown again, their things moved from here.
  clear('text', 'add_player', 'player_list', 'remove_entity')
  const d = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedLate', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  d.got = {}
  d.on('error', e => console.log('ERR', e && e.message))
  d.on('packet', des => { const n = des.data.name; (d.got[n] = d.got[n] || []).push(des.data.params) })
  await new Promise(ok => d.once('spawn', ok))
  await sleep(1200)
  const late = (c.got.add_player || []).find(p => p.username === 'BedLate')
  check('the plugin\'s own line says who joined', late && (c.got.text || []).some(t => t.message === '§a+ §7BedLate'), short(c.got.text))
  fs.appendFileSync(consoleFile, 'perm player BedLate add staff.vanish\nperm player BedPlug add -staff.vanish\n')
  await sleep(700)
  const vanish = async () => {
    clear('add_player', 'remove_entity', 'player_list')
    d.queue('command_request', { command: '/vanish', origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(600)
    return { came: (c.got.add_player || []).map(p => p.username), left: (c.got.remove_entity || []).some(p => p.entity_id_self === late.runtime_id || Number(p.entity_id_self) === Number(late.runtime_id)), list: (c.got.player_list || []).map(p => short(p.records.map(x => x.type))) }
  }
  // Names above heads: a plugin's, and those of real teams.
  const tagOf = m => ((m || []).find(x => x.key === 'nametag') || {}).value
  const renamed = async line => {
    clear('set_entity_data')
    await run(line, 400)
    return (c.got.set_entity_data || []).filter(p => String(p.runtime_entity_id) === String(late.runtime_id)).map(p => tagOf(p.metadata)).filter(v => v !== undefined).pop()
  }
  const ranks = [await renamed('/rank BedLate gold [Cook]'), await renamed('/rank BedLate hide'), await renamed('/rank BedLate off')]
  check('/rank changes the name above a player\'s head, hides it and puts it back', short(ranks) === short(['§6[Cook] §r§6BedLate§r', '', 'BedLate']), short(ranks))
  await run('/team add plugcooks'); await run('/team modify plugcooks color aqua'); await run('/team modify plugcooks suffix " (cook)"')
  const teams = [await renamed('/team join plugcooks BedLate'), await renamed('/team remove plugcooks')]
  check('a team\'s colour and suffix show on Bedrock too', short(teams) === short(['§bBedLate§r§b (cook)§r', 'BedLate']), short(teams))
  await run('/rank BedLate red [Chef]')
  const out = await vanish()
  const back = await vanish()
  const chef = (c.got.add_player || []).filter(p => p.username === 'BedLate').map(p => tagOf(p.metadata)).pop()
  check('who sees a player later sees the name they have', chef === '§c[Chef] §r§cBedLate§r', short(chef))
  await run('/rank BedLate off')
  clear('player_list'); d.got.player_list = []
  await run('/tag &6The Boss')
  const entries = x => (x.got.player_list || []).flatMap(p => (p.records || [])).map(e => e.username)
  const boss = [entries(c), entries(d)]
  await run('/tag')
  check('a name of the plugin\'s choosing in the player list', short(boss) === short([['§6The Boss'], ['§6The Boss']]) && entries(d).pop() === 'BedPlug', short([boss, entries(d)]))
  c.got.text = []
  d.queue('command_request', { command: '/call where is spawn', origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
  await sleep(500)
  const calls = (c.got.text || []).map(t => t.message).filter(m => m && m.includes('needs help'))
  check('words to click on say what a click would do', calls.length === 1 && calls[0].includes('where is spawn') && calls[0].includes('[Go there]§r §7(/tp BedLate)') && calls[0].includes('[Answer]§r §7(/msg BedLate)'), short(calls))
  // The server list, as the game asks for it.
  const listed = () => new Promise(ok => {
    const s = require('dgram').createSocket('udp4')
    const ask = Buffer.concat([Buffer.from([1]), Buffer.alloc(8), Buffer.from('00ffff00fefefefefdfdfdfd12345678', 'hex'), Buffer.alloc(8, 7)])
    const end = v => { clearTimeout(t); s.close(); ok(v) }
    const t = setTimeout(() => end([]), 3000)
    s.on('message', m => { if (m[0] === 0x1c) end(m.subarray(35).toString().split(';')) })
    s.send(ask, port, '127.0.0.1')
  })
  await run('/listing &6Tonight: contest|&7From eight')
  const said = await listed()
  await run('/listing reset')
  const plain = await listed()
  check('/listing has the server list say something else, and back', said[1] === '§6Tonight: contest' && said[7] === '§7From eight' && plain[1] && plain[1] !== said[1] && plain[7] !== said[7], short([said, plain]))

  check('/vanish takes them out of this player\'s world and list, and brings them back', out.left && !out.came.length && short(out.list) === short(['["remove"]'])
    && short(back.came) === short(['BedLate']) && !back.left && short(back.list) === short(['["add"]']), short([out, back]))

  await run('/clear BedLate'); await run('/clear')
  await run('/item replace entity BedLate container.9 with minecraft:apple 5')
  clear('container_open', 'inventory_content', 'update_block')
  await run('/peek BedLate', 800)
  const open = (c.got.container_open || [])[0] || {}
  const content = (c.got.inventory_content || []).find(p => p.window_id === open.window_id) || { input: [] }
  const first = content.input[0] || {}
  const took = await request([{ type_id: 'take', legacy_type_id: 0, count: 5, source: slot('container', 0, first.stack_id), destination: slot('cursor', 0, 0) }])
  const laid = await request([{ type_id: 'place', legacy_type_id: 1, count: 5, source: slot('cursor', 0, first.stack_id), destination: slot('container', 35, 0) }])
  r = await run('/execute if items entity BedLate hotbar.8 minecraft:apple')
  const all = await run('/clear BedLate minecraft:apple 0')
  check('/peek opens another player\'s inventory, and moving things there moves them', content.input.length === 45 && first.network_id === idOf('minecraft:apple') && first.count === 5
    && took === 'ok' && laid === 'ok' && r.some(t => t.includes('Test passed')) && all.some(t => t.includes('5')), short([open, content.input.length, first, took, laid, r, all]))
  await close(open.window_id, 'container')
  clear('container_open', 'inventory_content', 'update_block')
  await run('/peek BedLate ender', 800)
  const chest = (c.got.container_open || [])[0] || {}
  const inside = (c.got.inventory_content || []).find(p => p.window_id === chest.window_id) || { input: [] }
  check('and their ender chest', chest.window_type === 'container' && inside.input.length === 27, short([chest, inside.input.length]))
  await close(chest.window_id, 'container')
  c.got.text = []
  fs.appendFileSync(consoleFile, 'kick BedLate\n')
  await sleep(1000)
  d.close()
  check('and who left', (c.got.text || []).some(t => t.message === '§c- §7BedLate'), short(c.got.text))
  fs.appendFileSync(consoleFile, 'perm player BedLate remove staff.vanish\nperm player BedPlug remove -staff.vanish\n')
}

// The warden plugin's side of the API, as a Bedrock player gets it.
async function warden(c, run, texts, bx, feet, bz) {
  const hx = bx + 30, hz = bz + 30, by = feet - 1 // the ground block under the home
  const eye = { x: hx + 0.5, y: feet + 1.62, z: hz + 0.5 }
  const tips = () => (c.got.text || []).filter(t => t.type === 'tip' || t.type === 'jukebox_popup' || t.type === 'popup').map(t => t.message)

  // A login the plugin refuses, with its reason.
  const g = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'GrieferBed', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  let why = null
  g.on('packet', des => { if (des.data.name === 'disconnect') why = des.data.params })
  g.on('kick', p => { why = why || p })
  g.on('error', () => {})
  for (let i = 0; i < 40 && !why; i++) await sleep(100)
  check('a plugin refuses a login with its reason', why && JSON.stringify(why).includes('does not let griefers in'), short(why))
  try { g.close() } catch (e) {}

  let r = await run('/me sells spam')
  check('a plugin stops a vanilla command', r.some(t => t.includes('frowns at spam')) && !r.some(t => t.includes('sells spam')), short(r))

  // A home in the plugin's store, and the sound it plays on the way back.
  await run(`/tp BedPlug ${hx} ${feet} ${hz}`, 500)
  r = await run('/sethome')
  check('/sethome saves to the plugin store', r.some(t => t.includes('Home set')), short(r))
  await run(`/tp BedPlug ${hx - 12} ${feet + 4} ${hz}`, 500)
  c.got.move_player = []; c.got.play_sound = []
  r = await run('/home', 800)
  const mv = (c.got.move_player || []).pop()
  check('/home teleports back', r.some(t => t.includes('Welcome home')) && mv && Math.abs(mv.position.x - (hx + 0.5)) < 1 && Math.abs(mv.position.z - (hz + 0.5)) < 1, short(r) + ' ' + short(mv && mv.position))
  const snd = (c.got.play_sound || []).find(p => p.name === 'mob.endermen.portal')
  check('the plugin plays a sound, under its Bedrock name', snd && Math.abs(snd.coordinates.x / 8 - (hx + 0.5)) < 1 && Math.abs(snd.coordinates.y / 8 - feet) < 1 && snd.volume === 1, short(c.got.play_sound))
  for (let i = 0; i < 4; i++) { input(c, eye); await sleep(50) }

  // Mobs: spawned with a name, listed, protected, removed.
  c.got.add_entity = []
  r = await run('/pet minecraft:cow', 900)
  const cow = (c.got.add_entity || []).find(p => p.entity_type === 'minecraft:cow')
  check('/pet spawns a mob', r.some(t => t.includes('Spawned minecraft:cow #')) && cow, short(r) + ' ' + short((c.got.add_entity || []).map(p => p.entity_type)))
  const tag = cow && cow.metadata.find(m => m.key === 'nametag')
  check('the mob shows the name the plugin gave it', tag && tag.value === "BedPlug's pet", short(tag))
  r = await run('/nearby')
  check('the plugin lists nearby entities', r.some(t => t.includes('minecraft:cow')), short(r))
  await run(`/damage @e[type=cow,name="BedPlug's pet",limit=1] 6 minecraft:player_attack by BedPlug`, 600)
  const hurt = tips()
  r = await run(`/data get entity @e[type=cow,name="BedPlug's pet",limit=1] Health`)
  check('a plugin cancels damage to a mob', r.some(t => t.includes('10.0')) && hurt.some(t => t.includes('Pets cannot be hurt')), short(r) + ' ' + short(hurt))
  c.got.remove_entity = []
  r = await run('/unpet', 700)
  check('the plugin removes an entity', r.some(t => t.includes('Sent 1 pet(s) away')) && (c.got.remove_entity || []).length >= 1, short(r))

  // An item with a name, lore and an enchantment.
  await run('/clear')
  c.got.inventory_slot = []
  r = await run('/excalibur', 900)
  check('a rich item goes in and reads back', r.some(t => t.includes('Excalibur: sharpness 5, 1 line(s) of lore')), short(r))
  const sword = JSON.stringify((c.got.inventory_slot || []).filter(p => p.item && p.item.network_id !== 0).pop() || null, (k, x) => typeof x === 'bigint' ? x.toString() : x)
  check('the item shows its name, lore and enchantment on Bedrock', sword.includes('§6Excalibur') && sword.includes('Forged by a plugin') && sword.includes('"ench"'), sword.slice(0, 600))

  // Health, effects, experience.
  c.got.mob_effect = []
  r = await run('/heal', 900)
  check('/heal sets health, effects and experience', r.some(t => t.includes('Healed to 20 with 1 effect(s), level 1')) && (c.got.mob_effect || []).length >= 1, short(r) + ' effects ' + (c.got.mob_effect || []).length)

  // Containers, world facts, plugin messages.
  await run(`/setblock ${hx} ${by} ${hz} minecraft:chest`)
  r = await run('/fill-chest', 800)
  check('the plugin fills a container', r.some(t => t.includes('holds 6 item(s)')), short(r))
  await run(`/setblock ${hx} ${by} ${hz} minecraft:grass_block`)
  r = await run('/report')
  check('/report reads the server and the world', r.some(t => t.includes('for Java 26.4.1 and Bedrock') && /plugins: (\w+,)*showcase,(\w+,)*warden/.test(t) && t.includes('biome minecraft:')), short(r))
  r = await run('/ping-plugins', 800)
  check('plugins send each other messages', r.some(t => t.includes('Pong from showcase to warden (BedPlug)')), short(r))

  // Lightning and particles.
  c.got.add_entity = []; c.got.spawn_particle_effect = []
  r = await run('/zap', 900)
  check('/zap strikes lightning with particles', r.some(t => t.includes('Zap!')) && (c.got.add_entity || []).some(p => p.entity_type === 'minecraft:lightning_bolt') && (c.got.spawn_particle_effect || []).length >= 1,
    short(r) + ' ' + short((c.got.add_entity || []).map(p => p.entity_type)) + ' particles ' + (c.got.spawn_particle_effect || []).length)

  // Sneaking reaches the plugin.
  c.got.text = []
  for (let i = 0; i < 4; i++) { input(c, eye, { input_data: ['vertical_collision', 'sneaking'] }); await sleep(50) }
  await sleep(300)
  check('the plugin hears about sneaking', tips().some(t => t.includes('Sneaking')), short(c.got.text))
  for (let i = 0; i < 3; i++) { input(c, eye); await sleep(50) }

  // Dropping an item the plugin keeps in the inventory.
  await run('/kill @e[type=item]')
  c.got.inventory_slot = []
  await run('/item replace entity BedPlug hotbar.0 with minecraft:bedrock', 600)
  const held = (c.got.inventory_slot || []).filter(p => p.slot === 0 && p.item && p.item.network_id !== 0).pop()
  c.got.text = []; c.got.add_item_entity = []; c.got.item_stack_response = []
  c.queue('item_stack_request', { requests: [{ request_id: -5, actions: [
    { type_id: 'drop', legacy_type_id: 3, count: 1, source: slot('hotbar', 0, held ? held.item.stack_id : 0), randomly: false }],
    custom_names: [], cause: 'chat_public' }] })
  await sleep(700)
  r = await run('/execute if items entity BedPlug hotbar.0 minecraft:bedrock')
  check('a plugin stops an item being dropped', (c.got.add_item_entity || []).length === 0 && r.some(t => t.includes('Test passed')), short(r) + ' items ' + (c.got.add_item_entity || []).length + ' ' + short(c.got.item_stack_response))
  await run('/clear')

  // Signs: what a Bedrock player writes is rewritten by the plugin.
  await run(`/tp BedPlug ${hx} ${feet} ${hz}`, 500)
  c.got.inventory_slot = []
  await run('/item replace entity BedPlug hotbar.0 with minecraft:oak_sign', 600)
  const sign = (c.got.inventory_slot || []).filter(p => p.slot === 0 && p.item && p.item.network_id !== 0).pop()
  c.got.open_sign = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: hx + 2, y: by, z: hz }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: sign ? sign.item : { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } },
      player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(600)
  const str = v => ({ type: 'string', value: v })
  c.queue('block_entity_data', { position: { x: hx + 2, y: feet, z: hz }, nbt: { type: 'compound', name: '', value: { id: str('Sign'),
    FrontText: { type: 'compound', value: { Text: str('oh darn\nit rains') } }, BackText: { type: 'compound', value: { Text: str('') } } } } })
  await sleep(500)
  r = await run(`/data get block ${hx + 2} ${feet} ${hz} front_text.messages`)
  check('a plugin rewrites what a Bedrock player writes on a sign', (c.got.open_sign || []).length === 1 && r.some(t => t.includes('oh d*rn') && t.includes('it rains')), short(r) + ' ' + short(c.got.open_sign))
  await run(`/setblock ${hx + 2} ${feet} ${hz} minecraft:air`)

  // Books: the plugin refuses to sign a secret one, which stays a book and quill.
  await run('/item replace entity BedPlug hotbar.0 with minecraft:writable_book', 600)
  c.queue('book_edit', { inventory_slot: 0, type: 'replace_page', page_number: 0, text: 'The vault code is 1234', photo_name: '' })
  c.got.text = []
  c.queue('book_edit', { inventory_slot: 0, type: 'sign', title: 'Secret plans', author: 'BedPlug', xuid: '' })
  await sleep(500)
  const refused = texts().some(t => t.includes('Secrets stay unsigned'))
  r = await run('/execute if items entity BedPlug hotbar.0 minecraft:writable_book')
  check('a plugin refuses to sign a book, which stays a book and quill', refused && r.some(t => t.includes('Test passed')), short(texts()) + ' ' + short(r))
  c.queue('book_edit', { inventory_slot: 0, type: 'sign', title: 'Stories', author: 'BedPlug', xuid: '' })
  await sleep(500)
  r = await run('/execute if items entity BedPlug hotbar.0 minecraft:written_book')
  check('other books are signed', r.some(t => t.includes('Test passed')), short(r))
  await run('/clear')
}

// What players do, as events (API 0.44), with the herald plugin: whoever listens is told of
// each, and what is forbidden does not happen. A Bedrock player walks through what reaches
// the server in packets of its own: the slot in the hand, chests, beds, mounts, crafting.
async function news(c, run, eye, me) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  // (The advancements earned on the way are told too; they are not what is looked for here.)
  // (So are blows, after what they did.)
  const struck = []
  const told = lines => lines.map(t => t.replace(/§./g, '')).filter(t => t.startsWith('* ') && !t.includes(' has done ')).map(t => t.slice(2)).filter(t => !t.includes(' strikes at ') || !struck.push(t))
  // What is told while `act` runs and shortly after.
  const during = async (act, ms) => { c.got.text = []; await act(); await sleep(ms || 400); return told((c.got.text || []).map(t => t.message)) }
  const none = { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }
  const click = (at, face) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: at, face, hotbar_slot: 0, hand: 'main_hand',
      held_item: none, player_pos: eye, click_pos: { x: 0.5, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  const hold = n => c.queue('mob_equipment', { runtime_entity_id: me, item: none, slot: n, selected_slot: n, window_id: 'inventory' })
  const home = `/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5}`
  await run('/clear'); await run('/time set noon'); await run('/gamemode creative'); await run(home)
  hold(0); await sleep(200)
  let r = await run('/herald listen')
  check('/herald listen on Bedrock', r.some(t => t.includes('BedPlug hears of everything now')), short(r))

  const went = told(await run(`/tp BedPlug ${fx + 3.5} ${fy} ${fz + 0.5}`))
  await run('/herald forbid teleporting')
  c.got.move_player = []
  const kept = told(await run(home))
  const moved = (c.got.move_player || []).length
  await run('/herald allow teleporting'); await run(home)
  for (let i = 0; i < 3; i++) { input(c, { x: fx + 0.5, y: eye.y, z: fz + 0.5 }); await sleep(50) }
  check('a plugin keeps a Bedrock player where they are', went.length === 1 && went[0].startsWith('a command takes BedPlug to') && kept.length === 1 && kept[0].endsWith('but that is forbidden') && moved === 0,
    short([went, kept, moved]))

  const slots = [...await during(() => hold(6)), ...await during(() => hold(0))]
  check('it hears of the slot in a Bedrock hand', JSON.stringify(slots) === '["BedPlug turns from slot 0 to 6","BedPlug turns from slot 6 to 0"]', short(slots))

  // An emote (API 0.86). Its own player's game plays it; the server sends it back to nobody.
  c.got.emote = []
  const emotes = () => c.queue('emote', { entity_id: me, emote_id: '4c8ae710-df2e-47cd-814d-cc7bf21a3d67', emote_length_ticks: 60, xuid: '', platform_id: '', flags: 0 })
  const danced = await during(emotes)
  await run('/herald forbid emotes'); const still = await during(emotes); await run('/herald allow emotes')
  check('it hears of an emote', JSON.stringify([danced, still]) === '[["BedPlug does an emote"],["BedPlug does an emote, but that is forbidden"]]' && !(c.got.emote || []).length, short([danced, still]))

  // A click (or tap) at nothing, which the game reports as such.
  await run('/item replace entity BedPlug weapon.mainhand with minecraft:stick')
  const swung = await during(() => input(c, { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, { input_data: ['vertical_collision', 'missed_swing'] }))
  check('it hears of a swing at nothing on Bedrock', JSON.stringify(swung) === '["BedPlug swings a stick at nothing"]' && JSON.stringify(struck) === '["BedPlug strikes at nobody (100% ready)"]', short([swung, struck]))

  // Running, jumping, flying and gliding (API 0.63).
  const at0 = { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, keys = (...flags) => () => input(c, at0, { input_data: ['vertical_collision', ...flags] })
  const ways = [...await during(keys('start_sprinting')), ...await during(keys('stop_sprinting')), ...await during(async () => {
    for (const up of [0.42, 0.75, 1.0, 1.17, 1.25, 1.17, 1.0, 0.76, 0.44, 0.04]) { input(c, { ...at0, y: at0.y + up }, { input_data: [] }); await sleep(50) }
    input(c, at0); await sleep(50)
  })]
  check('who runs and jumps on Bedrock', JSON.stringify(ways) === '["BedPlug starts running","BedPlug stops running","BedPlug jumps"]', short(ways))
  await run('/herald forbid flying')
  c.got.update_abilities = []
  const low = await during(keys('start_flying'))
  const flags = (((c.got.update_abilities || []).pop() || {}).abilities || [{}])[0].enabled || {}
  await run('/herald allow flying')
  const high = [...await during(keys('start_flying')), ...await during(keys('stop_flying'))]
  check('who flies on Bedrock, and who may not', JSON.stringify([low, high]) === '[["BedPlug takes off, but that is forbidden"],["BedPlug takes off","BedPlug stops flying"]]' && flags.may_fly === true && !flags.flying,
    short([low, high, flags]))
  const dressed = told(await run('/item replace entity BedPlug armor.chest with minecraft:elytra', 500))
  await run(`/tp BedPlug ${fx + 0.5} ${fy + 12} ${fz + 0.5}`)
  const falls = { ...at0, y: at0.y + 11.9 }
  for (let i = 0; i < 3; i++) { input(c, falls, { input_data: [] }); await sleep(50) }
  const glides = [...await during(() => input(c, falls, { input_data: ['start_gliding'] })), ...await during(() => input(c, falls, { input_data: ['stop_gliding'] }))]
  check('who wears an elytra on Bedrock, and glides', JSON.stringify([dressed, glides]) === '[["BedPlug has elytra on the chest, not nothing"],["BedPlug glides","BedPlug stops gliding"]]', short([dressed, glides]))

  // Whatever glides on Java is elytra to the client while it is worn, and itself anywhere else.
  const known = (c.got.item_registry || []).flatMap(p => p.itemstates || [])
  const holds = (window, at) => {
    const it = ((c.got.inventory_slot || []).filter(p => p.window_id === window && p.slot === at).pop() || {}).item
    if (!it || !it.network_id) return it ? 'nothing' : 'not told'
    const nbt = (it.extra.nbt && it.extra.nbt.nbt.value) || {}
    return `${(known.find(i => i.runtime_id === it.network_id) || {}).name} "${nbt.display ? nbt.display.value.Name.value : ''}" ${nbt.Damage ? nbt.Damage.value : 0}`
  }
  c.got.inventory_slot = []
  await run('/item replace entity BedPlug armor.chest with minecraft:diamond_chestplate[glider={},damage=264]', 500)
  const worn = holds('armor', 1), plate = c.got.inventory_slot.filter(p => p.window_id === 'armor').pop()
  const wings = [...await during(() => input(c, falls, { input_data: ['start_gliding'] })), ...await during(() => input(c, falls, { input_data: ['stop_gliding'] }))]
  c.got.inventory_slot = []
  c.queue('item_stack_request', { requests: [{ request_id: -901, custom_names: [], cause: 'chat_public', actions: [
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('armor', 1, plate && plate.item.stack_id), destination: slot('cursor', 0, 0) }] }] })
  await sleep(400)
  check('a chestplate that glides is elytra to Bedrock\'s game while it is worn', JSON.stringify([worn, wings, holds('ui', 0)]) ===
    JSON.stringify(['minecraft:elytra "§rDiamond Chestplate" 216', ['BedPlug glides', 'BedPlug stops gliding'], 'minecraft:diamond_chestplate "" 264']), short([worn, wings, holds('ui', 0)]))
  await run('/clear BedPlug minecraft:diamond_chestplate')
  await run('/item replace entity BedPlug armor.chest with air'); await run(home)
  for (let i = 0; i < 3; i++) { input(c, at0); await sleep(50) }

  const chest = { x: fx + 1, y: fy, z: fz }
  await run(`/setblock ${chest.x} ${chest.y} ${chest.z} minecraft:chest`)
  await run('/herald forbid containers')
  c.got.container_open = []
  const shut = await during(() => click(chest, 1), 600)
  const closed = c.got.container_open.length
  await run('/herald allow containers')
  c.got.container_open = []
  const opened = await during(() => click(chest, 1), 600)
  const open = c.got.container_open[0]
  opened.push(...await during(() => c.queue('container_close', { window_id: open ? open.window_id : 1, window_type: 'container', server: false })))
  check('a chest stays shut on Bedrock when a plugin says so', shut.length === 1 && shut[0].endsWith('but that is forbidden') && closed === 0 && open && opened.length === 2 &&
    opened[0].startsWith('BedPlug looks into the chest') && opened[1] === 'BedPlug closes it (minecraft:generic_9x3)', short([shut, closed, opened]))
  await run(`/setblock ${chest.x} ${chest.y} ${chest.z} air`)

  await run(`/setblock ${fx + 1} ${fy} ${fz + 1} minecraft:red_bed[facing=south,part=foot]`)
  await run(`/setblock ${fx + 1} ${fy} ${fz + 2} minecraft:red_bed[facing=south,part=head]`)
  await run('/time set midnight')
  const bed = { x: fx + 1, y: fy, z: fz + 1 }, where = `${fx + 1} ${fy} ${fz + 2}`
  await run('/herald forbid sleeping')
  const awake = await during(() => click(bed, 1), 500)
  await run('/herald allow sleeping')
  const night = await during(() => click(bed, 1), 600)
  night.push(...await during(() => c.queue('player_action', { runtime_entity_id: me, action: 'stop_sleeping', position: { x: 0, y: 0, z: 0 }, result_position: { x: 0, y: 0, z: 0 }, face: 0 }), 500))
  check('who sleeps on Bedrock, and who may not', JSON.stringify([awake, night]) === JSON.stringify([[`BedPlug lies down at ${where}, but that is forbidden`], [`BedPlug lies down at ${where}`, `BedPlug gets up from ${where}`]]),
    short([awake, night]))
  await run('/time set noon'); await run(`/fill ${fx + 1} ${fy} ${fz + 1} ${fx + 1} ${fy} ${fz + 2} air`); await run(home)

  c.got.add_entity = []
  await run(`/summon minecraft:oak_boat ${fx + 2.5} ${fy} ${fz + 0.5} {Tags:["news"]}`, 500)
  const boat = BigInt(((c.got.add_entity || []).find(p => p.entity_type === 'minecraft:boat') || { runtime_id: 0 }).runtime_id)
  const tap = () => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: boat, action_type: 'interact', hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 } } } })
  await run('/herald forbid riding')
  c.got.set_entity_link = []
  const off = await during(tap)
  const seated = (c.got.set_entity_link || []).filter(p => p.link.type !== 0 && BigInt(p.link.rider_entity_id) === me).length
  await run('/herald allow riding')
  const ride = await during(tap)
  ride.push(...await during(() => c.queue('interact', { action_id: 'leave_vehicle', target_entity_id: boat, has_position: false })))
  check('who rides on Bedrock, and who may not', JSON.stringify([off, seated, ride]) === '[["BedPlug gets on an oak boat, but that is forbidden"],0,["BedPlug gets on an oak boat","BedPlug gets off an oak boat"]]',
    short([off, seated, ride]))
  await run('/kill @e[tag=news]'); await run(home)

  // Crafting: planks out of a log in the inventory's grid.
  c.got.inventory_slot = []
  await run('/item replace entity BedPlug hotbar.0 with minecraft:oak_log 1', 600)
  const log = (c.got.inventory_slot || []).filter(p => p.slot === 0 && p.item && p.item.network_id !== 0).pop()
  const cd = (c.got.crafting_data || [])[0]
  const planks = ((cd && cd.shapeless_recipes) || []).find(x => x.input.length === 1 && x.output[0].count === 4 && /[":]oak_log/.test(JSON.stringify(x.input, (k, v) => typeof v === 'bigint' ? String(v) : v)))
  let nextReq = -901
  const request = async actions => {
    const id = nextReq; nextReq -= 2
    c.got.item_stack_response = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
    await sleep(500)
    return (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id)
  }
  const inGrid = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 0, log ? log.item.stack_id : 0), destination: slot('crafting_input', 28, 0) }])
  const g = inGrid && inGrid.containers && inGrid.containers.find(k => k.slot_type.container_id === 'crafting_input')
  const at = g && g.slots.find(k => k.slot === 28)
  let done
  const made = planks ? await during(async () => { done = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: planks.network_id, times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('crafting_input', 28, at ? at.item_stack_id : 0) },
    { type_id: 'take', legacy_type_id: 0, count: 4, source: slot('creative_output', 50, 0), destination: slot('hotbar', 8, 0) }]) }) : []
  check('what a Bedrock player crafts', JSON.stringify(made) === '["BedPlug makes 4 oak planks (minecraft:oak_planks)"]', short([made, done && done.status, planks && planks.input, inGrid && inGrid.status]))
  r = await run('/herald listen')
  check('/herald listen again ends it', r.some(t => t.includes('BedPlug hears no more')), short(r))
  await run('/clear')
}

// What the game counts and where things are (API 0.64), with the scout plugin. The border one player
// has is a wall of barriers on Bedrock, which has no world border of its own.
async function scout(c, run, eye) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const texts = () => (c.got.text || []).map(t => (t.message || '').replace(/§./g, ''))
  await run('/gamemode creative'); await run('/clear')
  await run(`/fill ${fx - 9} ${fy} ${fz - 9} ${fx + 9} ${fy + 2} ${fz + 9} air`); await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5}`, 600)
  for (let i = 0; i < 4; i++) { input(c, eye); await sleep(50) }
  c.got.text = []
  let r = (await run('/find biome minecraft:plains', 700)).map(t => t.replace(/§./g, ''))
  const all = [...r, ...texts()]
  check('a plugin finds the nearest biome for a Bedrock player', all.some(t => t.includes(`minecraft:plains is 0 blocks to the east, at ${fx} ${fz}`)), short(all))

  // Marks on the locator bar (API 0.88): a flag where the search leads, and one that goes along with
  // somebody. (They have ids of Flint's, F1173A2C-0000-4000 and on, which the library reads back to front.)
  const bar = () => (c.got.locator_bar || []).flatMap(p => p.waypoints).filter(w => w.group_handle.startsWith('00400000-2c3a-17f1'))
    .map(w => ({ action: w.action, at: w.waypoint.world_position && w.waypoint.world_position.position, texture: w.waypoint.texture_path, size: w.waypoint.icon_size, color: w.waypoint.color, id: w.group_handle }))
  await run('/find off', 400) // (the flag at the biome)
  c.got.locator_bar = []
  const village = [...await run('/find structure #minecraft:village', 6000, ' blocks to the ')].map(t => t.match(/at (-?\d+) (-?\d+)/)).find(m => m)
  await sleep(300)
  let marks = bar()
  const flag = marks.find(m => m.action === 'add') || {}
  check('a flag leads a Bedrock player to a village', village && flag.at && flag.at.x === +village[1] + 0.5 && flag.at.z === +village[2] + 0.5 && flag.texture === 'textures/flint/marks/scout/flag' &&
    flag.size && flag.size.x === 1 && (flag.color >>> 0) === 0xffff5555, short(marks) + ' ' + short(village))
  c.got.locator_bar = []
  r = await run('/find off', 400)
  marks = bar()
  check('until they do not want it any more', marks.length === 1 && marks[0].action === 'remove' && marks[0].id === flag.id, short(marks) + short(r))

  r = (await run('/record', 700)).join(' ')
  check('and tells what they have done', /\d+ blocks mined, \d+ mobs killed, \d+ blocks walked/.test(r) && /\d+ of 1\d\d advancements/.test(r), r)
  r = (await run('/camp', 700)).join(' ')
  const grove = await run(`/execute if biome ${fx + 8} ${fy} ${fz} minecraft:cherry_grove`)
  check('/camp works for them', r.includes('This is your camp') && r.includes('You unpack') && grove.some(t => t.includes('Test passed')), short([r, grove]))
  await run('/clear')

  const walls = () => {
    const at = new Map()
    for (const p of c.got.update_block || []) if ((p.layer || 0) === 0) at.set([p.position.x, p.position.y, p.position.z].join(' '), p.block_runtime_id)
    return [...at].filter(([, b]) => b === blockHash('minecraft:barrier')).map(([p]) => p)
  }
  const ticks = async n => { for (let i = 0; i < n; i++) { input(c, eye); await sleep(50) } }
  c.got.update_block = []; c.got.player_fog = []
  r = (await run('/ring 9 1', 100)).join(' ')
  await ticks(40)
  // Closed in on four blocks: the walls stand on the third block to each side of the middle.
  const stand = walls(), fog = (c.got.player_fog || []).length
  const side = (dx, dz) => stand.includes([fx + dx, fy, fz + dz].join(' '))
  check('a border of their own stands round them as barriers', r.includes('closes in on you') && side(3, 0) && side(-3, 0) && side(0, 3) && side(0, -3) && !side(1, 0) && !side(5, 0) && fog > 0,
    short([r, stand.length, stand.slice(0, 12), fog]))
  r = (await run('/ring off', 300)).join(' ')
  await ticks(10)
  check('/ring off takes them away again', r.includes('The ring is gone') && walls().length === 0, short([r, walls().slice(0, 8)]))
  await run('/clear'); await run('/spawnpoint BedPlug 0 -60 0')
}

// Blows of a plugin's own (API 0.65), with the duel plugin: animations of the body, by their names.
async function duel(c, run, eye, me) {
  const at = { x: Math.floor(eye.x) + 0.5, y: eye.y, z: Math.floor(eye.z) + 0.5 }
  await run('/gamemode creative'); await run('/clear'); await run(`/tp BedPlug ${at.x} ${Math.round(eye.y - 1.62)} ${at.z}`, 600)
  const r = (await run('/duel sword')).join(' ')
  const none = { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }
  c.queue('mob_equipment', { runtime_entity_id: me, item: none, slot: 0, selected_slot: 0, window_id: 'inventory' })
  const ticks = async (n, first = [], all = []) => { for (let i = 0; i < n; i++) { input(c, at, { input_data: ['vertical_collision', ...all, ...(i ? [] : first)] }); await sleep(50) } }
  const played = () => (c.got.animate_entity || []).filter(p => p.controller === 'flint.player_move' && p.runtime_entity_ids.some(i => BigInt(i) === me)).map(p => p.animation.replace('animation.flint.player.', ''))
  await ticks(20); c.got.animate_entity = []
  for (let i = 0; i < 3; i++) await ticks(21, ['missed_swing'])
  await ticks(8)
  check('blows with a plugin\'s sword follow each other on Bedrock', short(played()) === short(['duel.slash', 'rest', 'duel.backslash', 'rest', 'duel.whirl', 'rest']), short([r, played()]))
  c.got.animate_entity = []
  await ticks(12, [], ['sneaking']); const down = played()
  await ticks(6)
  check('who sneaks with it stands on guard there too', short(down) === short(['duel.guard']) && short(played()) === short(['duel.guard', 'rest']), short([down, played()]))
  await run('/clear')
}

// A plugin's trade screen (API 0.66), with the market plugin: Bedrock's opens on a villager, here one
// that nobody sees.
async function market(c, run, eye, me) {
  const texts = () => (c.got.text || []).map(t => (t.message || '').replace(/§./g, ''))
  await run('/gamemode survival'); await run('/clear')
  for (const n of ['inventory_slot', 'inventory_content', 'add_entity', 'set_entity_link', 'update_trade', 'remove_entity']) c.got[n] = []
  await run('/item replace entity BedPlug hotbar.0 with minecraft:emerald 3', 600)
  const emeralds = (c.got.inventory_slot || []).filter(p => p.slot === 0 && p.item && p.item.network_id !== 0).pop()
  await run('/market', 700)
  const trade = (c.got.update_trade || [])[0], clerk = (c.got.add_entity || []).find(p => /villager/.test(p.entity_type))
  const link = (c.got.set_entity_link || []).map(p => p.link).pop()
  const offers = trade ? trade.offers.value.Recipes.value.value : []
  // (The library reads the villager's id without its sign, which doubles it.)
  const scale = clerk && (clerk.metadata.find(m => m.key === 'scale') || {}).value
  check('a plugin\'s trade screen opens on a villager that nobody sees', trade && clerk && trade.display_name === 'The Market' && offers.length === 3
    && BigInt(trade.villager_unique_id) / 2n === BigInt(clerk.unique_id) && scale === 0 && link && BigInt(link.ridden_entity_id) === me && BigInt(link.rider_entity_id) === BigInt(clerk.unique_id),
  short([trade && [trade.display_name, trade.villager_unique_id, offers.length], clerk && [clerk.unique_id, scale], link]))
  let nextReq = -1301
  const slot = (container_id, s, stack_id) => ({ slot_type: { container_id }, slot: s, stack_id })
  const request = async actions => {
    const id = nextReq; nextReq -= 2
    c.got.item_stack_response = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
    await sleep(500)
    return (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id)
  }
  const put = await request([{ type_id: 'place', legacy_type_id: 1, count: 3, source: slot('hotbar', 0, emeralds ? emeralds.item.stack_id : 0), destination: slot('trade2_ingredient1', 4, 0) }])
  const g = put && put.containers && put.containers.find(k => k.slot_type.container_id === 'trade2_ingredient1')
  const netId = offers.length ? offers[0].netId.value : 0
  const done = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: netId, times_crafted: 2 },
    { type_id: 'consume', legacy_type_id: 5, count: 2, source: slot('trade2_ingredient1', 4, g ? g.slots[0].item_stack_id : 0) },
    { type_id: 'take', legacy_type_id: 0, count: 8, source: slot('creative_output', 50, 0), destination: slot('hotbar', 3, 0) }])
  c.queue('container_close', { window_id: trade ? trade.window_id : 0, window_type: 'none', server: false }); await sleep(500)
  const inv = (await run('/data get entity @s Inventory', 600)).join(' ').replace(/§./g, '')
  check('emeralds become the market\'s coins', done && done.status === 'ok' && /market:coin/.test(inv) && /count: 8/.test(inv) && /emerald/.test(inv), short([put && put.status, done && done.status, inv]))
  check('and the villager goes with the screen', clerk && (c.got.remove_entity || []).some(p => BigInt(p.entity_id_self) === BigInt(clerk.unique_id)), short(c.got.remove_entity))
  c.got.text = []
  const r = [...(await run('/market restock')), ...texts()]
  check('/market restock', r.some(t => t.includes('New swords are here')), short(r))
  // Somebody to sell it: to Bedrock another player, whose skin comes on a player list entry.
  await run(`/tp BedPlug ${eye.x} ${eye.y - 1.62} ${eye.z}`, 400)
  for (const n of ['add_player', 'update_trade', 'animate', 'text']) c.got[n] = []
  skins.length = 0
  const hired = await run('/market keeper', 700)
  for (let i = 0; i < 6; i++) { input(c, eye); await sleep(50) }
  const keeper = (c.got.add_player || []).find(p => p.username === '')
  check('a person of a plugin\'s stands there with the plugin\'s skin', keeper && skins.some(b => b.includes(Buffer.from('market:keeper'))), short(hired) + ' ' + short(keeper && keeper.runtime_id) + ' ' + skins.length)
  const who = keeper ? BigInt(keeper.runtime_id) : 0n
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: who, action_type: 'interact', hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 } } } })
  await sleep(600)
  const sells = (c.got.update_trade || []).length, waves = (c.got.animate || []).filter(p => p.action_id === 'swing_arm' && BigInt(p.runtime_entity_id) === who).length
  check('a tap opens the trade screen, and they wave', sells === 1 && waves === 1, short([sells, waves, c.got.animate]))
  c.queue('container_close', { window_id: sells ? c.got.update_trade[0].window_id : 0, window_type: 'none', server: false }); await sleep(400)
  await run('/market close')
  check('and they go home', (c.got.remove_entity || []).some(p => BigInt(p.entity_id_self) === who), short(c.got.remove_entity))
  await run('/clear')
}

// What is left behind (API 0.71): what the showcase plugin has a block and a mob drop, and the
// gravestone of the graves plugin that holds what a dead player had.
async function graves(c, run, eye, rid) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const name = id => (reg.find(e => e.runtime_id === id) || {}).name
  const texts = () => (c.got.text || []).map(t => t.message || '')
  const lies = () => (c.got.add_item_entity || []).map(p => `${name(p.item.network_id)} ${p.item.count}`).sort()
  const clear = () => { for (const n of ['add_item_entity', 'update_block', 'text', 'container_open', 'inventory_content', 'inventory_slot', 'spawn_experience_orb', 'add_entity']) c.got[n] = [] }
  const is = async (x, y, z, block) => (await run(`/execute if block ${x} ${y} ${z} ${block}`)).some(t => t.includes('Test passed'))
  const home = async () => { await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5} 0 0`, 600); for (let i = 0; i < 4; i++) { input(c, eye); await sleep(50) } }
  const dig = async (at, ms) => {
    input(c, eye, { block_action: [{ action: 'start_break', position: at, face: 1 }] })
    for (let t = 0; t < ms; t += 50) { input(c, eye); await sleep(50) }
    input(c, eye, { block_action: [{ action: 'predict_break', position: at, face: 1 }] })
    await sleep(500)
  }
  await run('/gamerule spawn_mobs false'); await run('/gamerule respawn_radius 0')
  await run(`/fill ${fx - 5} ${fy} ${fz - 5} ${fx + 5} ${fy + 3} ${fz + 5} air`); await run('/kill @e[type=!player]'); await run('/clear'); await home()
  await run('/gamemode survival')
  const at = { x: fx + 3, y: fy, z: fz }
  await run(`/setblock ${at.x} ${at.y} ${at.z} minecraft:glass`); clear()
  await dig(at, 650)
  const glass = lies()
  check('glass drops itself for a Bedrock player, as a plugin has it', glass.length === 1 && glass[0] === 'minecraft:glass 1', short(glass))
  await run('/kill @e[type=item]')
  // (One that drops something for sure: nobody asks about nothing.)
  await run(`/summon iron_golem ${fx + 3}.5 ${fy} ${fz + 3}.5 {NoAI:1b,CustomName:"Bob"}`); clear()
  await run('/kill @e[type=iron_golem]', 700)
  const tag = lies()
  check('and a mob with a name leaves a tag', tag.length === 1 && tag[0] === 'minecraft:name_tag 1', short(tag))
  await run('/kill @e[type=item]')

  // Death.
  await run('/item replace entity BedPlug hotbar.0 with minecraft:diamond_sword'); await run('/experience set BedPlug 5 levels'); await run('/experience set BedPlug 0 points')
  c.queue('mob_equipment', { runtime_entity_id: rid, item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, slot: 0, selected_slot: 0, window_id: 'inventory' })
  await sleep(200); clear()
  let r = await run('/soulbound', 600)
  const slot = (c.got.inventory_slot || []).filter(p => p.slot === 0 && p.item && p.item.network_id).pop()
  check('/soulbound binds the item in the hand', r.some(t => t.includes('Not even death will part you')) && slot && JSON.stringify(slot.item.extra, (k, v) => typeof v === 'bigint' ? String(v) : v).includes('Soulbound'), short(r) + ' ' + short(slot && slot.item))
  await run('/give BedPlug minecraft:dirt 64'); await run('/give BedPlug minecraft:bread 3'); clear()
  r = [...await run('/kill BedPlug', 800), ...texts()]
  const stone = (c.got.update_block || []).filter(p => p.position.x === fx && p.position.y === fy && p.position.z === fz && !p.layer).map(p => p.block_runtime_id >>> 0)
  const want = blockHashState('graves:grave', 'flint:facing', 'south') >>> 0
  check('a gravestone stands where a player died, and nothing lies there', r.some(t => t.includes(`Your things wait for you at ${fx} ${fy} ${fz}`)) && stone[stone.length - 1] === want && !lies().length, short([r, stone, want, lies()]))
  c.queue('respawn', { position: { x: 0, y: 0, z: 0 }, state: 2, runtime_entity_id: rid })
  c.queue('player_action', { runtime_entity_id: rid, action: 'respawn', position: { x: 0, y: 0, z: 0 }, result_position: { x: 0, y: 0, z: 0 }, face: 0 })
  await sleep(2500)
  const inv = (await run('/data get entity @s Inventory', 600)).join(' ').replace(/§./g, '')
  check('who comes back has what is bound to them, and nothing else', /diamond_sword/.test(inv) && !/dirt|bread/.test(inv), short(inv))
  eye = { x: fx + 0.5, y: eye.y, z: fz - 2.5 }
  await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz - 2.5} 0 0`, 800)
  for (let i = 0; i < 6; i++) { input(c, eye); await sleep(50) }
  clear()
  const grave = { x: fx, y: fy, z: fz }
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: grave, face: 2, hotbar_slot: 4, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } },
      player_pos: eye, click_pos: { x: 0.5, y: 0.5, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(900)
  const open = (c.got.container_open || [])[0]
  const holds = (c.got.inventory_content || []).filter(p => open && p.window_id === open.window_id).pop()
  const inside = holds ? holds.input.filter(i => i.network_id).map(i => `${name(i.network_id)} ${i.count}`) : []
  check('the grave opens for whom it is, with what they had in it', open && inside.join() === 'minecraft:dirt 64,minecraft:bread 3', short([open, inside]))
  if (open) { c.queue('container_close', { window_id: open.window_id, window_type: 'none', server: false }); await sleep(400) }
  clear()
  await dig(grave, 6000)
  const gone = await is(fx, fy, fz, 'minecraft:air')
  // (A stack falls out in pieces, as from a chest, which find together again.)
  const back = {}
  for (const t of await run('/execute as @e[type=item] run data get entity @s Item', 700)) {
    const plain = t.replace(/§./g, ''), id = /id: "minecraft:(\w+)"/.exec(plain), n = /count: (\d+)/.exec(plain)
    if (id) back[id[1]] = (back[id[1]] || 0) + (n ? +n[1] : 1)
  }
  check('broken, it gives it all back', gone && back.bread === 3 && back.dirt === 64 && Object.keys(back).length === 2, short([gone, back]))
  await sleep(1500)
  r = await run('/experience query BedPlug levels')
  check('and the experience', r.some(t => /has 1 experience level/.test(t.replace(/§./g, ''))), short(r))
  await run('/kill @e[type=item]'); await run('/clear'); await run('/experience set BedPlug 0 levels'); await run('/gamemode creative'); await run('/gamerule spawn_mobs false')
}

// The game's own screens (API 0.72), with the locks plugin: a chest of somebody else's, and what
// comes out of a crafting table, which the client works out for itself.
async function locks(c, run, eye) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const plain = o => JSON.stringify(o, (k, v) => typeof v === 'bigint' ? String(v) : v)
  const texts = () => (c.got.text || []).map(t => (t.message || '').replace(/§./g, ''))
  await run('/clear'); await run('/gamemode survival')
  await run(`/fill ${fx - 4} ${fy} ${fz - 4} ${fx + 4} ${fy + 3} ${fz + 4} air`); await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5} facing ${fx + 0.5} ${fy + 0.5} ${fz + 2.5}`, 600)
  // (Eyes at 1.62, the middle of the block 2 away and half a block up: 29 degrees down.)
  for (let i = 0; i < 4; i++) { input(c, { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, { yaw: 0, head_yaw: 0, pitch: 29 }); await sleep(50) }
  let nextReq = -1501
  const slot = (container_id, s, stack_id) => ({ slot_type: { container_id }, slot: s, stack_id })
  const request = async actions => {
    const id = nextReq; nextReq -= 2
    c.got.item_stack_response = []; c.got.text = []; c.got.inventory_content = []; c.got.set_title = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
    await sleep(500)
    return (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id)
  }
  const open = async at => {
    c.got.container_open = []; c.got.inventory_content = []
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: at, face: 2, hotbar_slot: 8, hand: 'main_hand',
        held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } },
        player_pos: { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, click_pos: { x: 0.5, y: 0.5, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(800)
    return (c.got.container_open || [])[0]
  }
  const shut = async w => { if (w) { c.queue('container_close', { window_id: w.window_id, window_type: 'none', server: false }); await sleep(400) } }
  const holding = async () => (await run('/data get entity @s Inventory', 600)).join(' ').replace(/§./g, '')

  const box = { x: fx, y: fy, z: fz + 2 }, where = `${box.x} ${box.y} ${box.z}`
  await run(`/setblock ${where} minecraft:barrel`)
  let r = await run('/lock')
  const kept = (await run(`/data get block ${where}`)).join(' ').replace(/§./g, '')
  const uuid = (/owner: "([0-9a-f-]+) BedPlug"/.exec(kept) || [])[1]
  // (Now it is Steve's.)
  await run(`/setblock ${where} air`); await run(`/setblock ${where} minecraft:barrel`)
  const path = kept.includes('minecraft:custom_data') ? 'components."minecraft:custom_data"."flint:plugins".locks.owner' : '"flint:plugins".locks.owner'
  await run(`/data modify block ${where} ${path} set value "00000000-0000-0000-0000-000000000001 Steve"`)
  await run(`/item replace block ${where} container.0 with minecraft:diamond 5`)
  await run('/item replace entity BedPlug hotbar.0 with minecraft:dirt 4', 500)
  const dirt = (c.got.inventory_slot || []).filter(p => p.slot === 0 && p.item && p.item.network_id).pop()
  let w = await open(box)
  const there = (c.got.inventory_content || []).filter(p => w && p.window_id === w.window_id).pop()
  const gem = there && there.input[0]
  const took = await request([{ type_id: 'take', legacy_type_id: 0, count: 5, source: slot('barrel', 0, gem ? gem.stack_id : 0), destination: slot('hotbar', 3, 0) }])
  const said = [...texts(), ...(c.got.set_title || []).map(t => plain(t).replace(/§./g, ''))]
  const put = await request([{ type_id: 'place', legacy_type_id: 1, count: 4, source: slot('hotbar', 0, dirt ? dirt.item.stack_id : 0), destination: slot('barrel', 1, 0) }])
  await shut(w)
  const inside = (await run(`/data get block ${where} Items`)).join(' ').replace(/§./g, '')
  check('a Bedrock player gets nothing out of a barrel somebody locked', r.some(t => t.includes('Only you take things out')) && uuid && gem && gem.count === 5 && took && took.status !== 'ok' && said.some(t => t.includes("This is Steve's")),
    short([r, kept, gem, took, said]))
  check('but may leave something there', put && put.status === 'ok' && /count: 5[^}]*"minecraft:diamond"/.test(inside) && /dirt/.test(inside), short([put, inside]))
  await run('/clear')

  // A sword at a table: the client shows its own, and is told of the one it has.
  const table = { x: fx, y: fy, z: fz + 2 }
  await run(`/setblock ${where} minecraft:crafting_table`)
  const cd = (c.got.crafting_data || [])[0] || {}, reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const itemId = n => (reg.find(i => i.name === n) || {}).runtime_id
  const recipe = n => (cd.shaped_recipes || []).find(x => x.output[0].network_id === itemId(n) && x.block === 'crafting_table')
  const lay = async (what, cells) => {
    c.got.inventory_slot = []
    for (let i = 0; i < what.length; i++) await run(`/item replace entity BedPlug hotbar.${i} with minecraft:${what[i]}`, 300)
    const ids = what.map((_, i) => ((c.got.inventory_slot || []).filter(p => p.slot === i && p.item && p.item.network_id).pop() || { item: {} }).item.stack_id || 0)
    w = await open(table)
    const r = await request(cells.map(([cell, from]) => ({ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', from, ids[from]), destination: slot('crafting_input', 32 + cell, 0) })))
    const g = r && r.containers && r.containers.find(k => k.slot_type.container_id === 'crafting_input')
    return { r, uses: cells.map(([cell]) => ({ type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('crafting_input', 32 + cell, ((g && g.slots.find(k => k.slot === 32 + cell)) || {}).item_stack_id || 0) })) }
  }
  const make = (n, uses) => {
    c.got.inventory_slot = []
    return request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: (recipe(n) || {}).network_id || 0, times_crafted: 1 }, ...uses,
      { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 7, 0) }])
  }
  let laid = await lay(['diamond 2', 'stick'], [[1, 0], [4, 0], [7, 1]])
  const sword = await make('minecraft:diamond_sword', laid.uses)
  const told = (c.got.inventory_slot || []).filter(p => p.slot === 7 && p.item && p.item.network_id).pop() || (c.got.inventory_content || []).filter(p => p.window_id === 'inventory').map(p => ({ item: p.input[7] })).pop()
  const inHand = told && told.item
  await shut(w)
  let inv = await holding()
  check('a sword from a Bedrock player\'s table says who made it', sword && sword.status === 'ok' && /Made by BedPlug/.test(inv) && inHand && plain(inHand).includes('Made by BedPlug'),
    short([laid.r && laid.r.status, sword && sword.status, inv, inHand, (c.got.inventory_content || []).map(p => p.window_id)]))
  await run('/clear')
  laid = await lay(['gunpowder 5', 'sand 4'], [0, 1, 2, 3, 4, 5, 6, 7, 8].map(i => [i, i % 2]))
  const tnt = await make('minecraft:tnt', laid.uses)
  await shut(w)
  inv = await holding()
  check('and nobody makes TNT', laid.r && laid.r.status === 'ok' && recipe('minecraft:tnt') && tnt && tnt.status !== 'ok' && !/tnt/.test(inv) && /gunpowder/.test(inv) && /sand/.test(inv), short([laid.r, tnt, inv]))
  await run('/clear'); await run('/gamemode creative'); await run(`/setblock ${where} air`)
}

// What the game does by itself (API 0.73), with the smithy plugin: an enchanting table that takes
// sticks, and armour that stops before it breaks.
async function smithy(c, run, eye) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z), at = { x: fx, y: fy, z: fz + 2 }, spot = `${at.x} ${at.y} ${at.z}`
  const texts = () => [...(c.got.text || []).map(t => t.message || ''), ...(c.got.set_title || []).map(t => t.text || '')].map(t => t.replace(/§./g, ''))
  const slot = (container_id, s, stack_id) => ({ slot_type: { container_id }, slot: s, stack_id })
  let nextReq = -1601
  const request = async actions => {
    const id = nextReq; nextReq -= 2
    c.got.item_stack_response = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
    await sleep(450)
    return (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id)
  }
  const idIn = (r, container, index) => (((r && r.containers || []).find(g => g.slot_type.container_id === container) || { slots: [] }).slots.find(s => s.slot === index) || {}).item_stack_id
  await run('/clear'); await run('/gamemode survival'); await run('/experience set BedPlug 30 levels')
  await run(`/fill ${fx - 4} ${fy} ${fz - 4} ${fx + 4} ${fy + 3} ${fz + 4} air`); await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5}`, 600)
  for (let i = 0; i < 4; i++) { input(c, { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, { yaw: 0, head_yaw: 0, pitch: 29 }); await sleep(50) }
  await run(`/setblock ${spot} minecraft:enchanting_table`)
  c.got.inventory_slot = []
  await run('/item replace entity BedPlug hotbar.0 with minecraft:stick'); await run('/item replace entity BedPlug hotbar.1 with minecraft:lapis_lazuli 9', 500)
  const held = [0, 1].map(i => ((c.got.inventory_slot || []).filter(p => p.slot === i && p.item && p.item.network_id).pop() || { item: {} }).item.stack_id || 0)
  c.got.container_open = []; c.got.player_enchant_options = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: at, face: 2, hotbar_slot: 8, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } },
      player_pos: { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, click_pos: { x: 0.5, y: 0.5, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(800)
  const w = (c.got.container_open || [])[0]
  const place = (n, count, container, s) => request([{ type_id: 'place', legacy_type_id: 1, count, source: slot('hotbar', n, held[n]), destination: slot(container, s, 0) }])
  const a = idIn(await place(0, 1, 'enchanting_input', 14), 'enchanting_input', 14), b = idIn(await place(1, 9, 'enchanting_lapis', 15), 'enchanting_lapis', 15)
  await sleep(300)
  const offers = (c.got.player_enchant_options || []).filter(p => p.options.length > 0).pop()
  const list = o => ['equip_enchants', 'held_enchants', 'self_enchants'].flatMap(k => o[k] || []).map(e => [e.id, e.level])
  const seen = offers ? offers.options.map(o => [o.cost, list(o)]) : []
  const zig = v => v >= 0 ? v * 2 : -v * 2 - 1
  const r = offers && offers.options[1] && await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: zig(offers.options[1].option_id), times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('enchanting_input', 14, a) },
    { type_id: 'place', legacy_type_id: 1, count: 1, source: slot('creative_output', 50, 0), destination: slot('enchanting_input', 14, 0) }])
  if (w) { c.queue('container_close', { window_id: w.window_id, window_type: w.window_type, server: false }); await sleep(500) }
  const inv = (await run('/data get entity @s Inventory', 600)).join(' ').replace(/§./g, '')
  // (Knockback is 12 in Bedrock's list.)
  check('an enchanting table offers a Bedrock player Knockback for a stick, and gives it', w && a && b && short(seen) === '[[1,[[12,1]]],[5,[[12,3]]]]' && r && r.status === 'ok' && /"minecraft:knockback": 3/.test(inv),
    short([!!w, a, b, seen, r, inv]))

  await run(`/setblock ${spot} air`); await run('/clear'); await run('/effect give @s instant_health 1 5')
  await run('/item replace entity @s armor.chest with minecraft:iron_chestplate[minecraft:damage=238]', 400)
  const worn = []
  for (let i = 0; i < 3; i++) {
    c.got.text = []; c.got.set_title = []
    await run('/damage @s 6 minecraft:mob_attack', 900)
    const said = texts().some(t => t.includes('Your iron chestplate needs mending'))
    worn.push([said, (/"minecraft:damage": (\d+)/.exec((await run('/data get entity @s equipment.chest', 400)).join(' ').replace(/§./g, '')) || [])[1]])
    await run('/effect give @s instant_health 1 5', 300)
  }
  check('and armour stops before it breaks', short(worn) === '[[false,"239"],[true,"239"],[true,"239"]]', short(worn))
  await run('/clear'); await run('/gamemode creative'); await run('/experience set BedPlug 0 levels')
}

// Enchantments of a plugin's own (API 0.74), with the runes plugin: how they look on an item, one
// from an enchanting table, and higher jumps.
async function runes(c, run, eye, rid) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z), at = { x: fx, y: fy, z: fz + 2 }, spot = `${at.x} ${at.y} ${at.z}`
  const slot = (container_id, s, stack_id) => ({ slot_type: { container_id }, slot: s, stack_id })
  let nextReq = -1801
  const request = async actions => {
    const id = nextReq; nextReq -= 2
    c.got.item_stack_response = []
    c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
    await sleep(450)
    return (c.got.item_stack_response || []).flatMap(p => p.responses).find(x => x.request_id === id)
  }
  const idIn = (r, container, index) => (((r && r.containers || []).find(g => g.slot_type.container_id === container) || { slots: [] }).slots.find(s => s.slot === index) || {}).item_stack_id
  const inSlot = i => ((c.got.inventory_slot || []).filter(p => p.slot === i && p.item && p.item.network_id).pop() || { item: {} }).item
  const written = i => short((((i.extra || {}).nbt || {}).nbt || {}).value || (i.extra || {}).nbt || {}).replace(/§./g, '')
  await run('/clear'); await run('/gamemode survival'); await run('/experience set BedPlug 30 levels')
  await run(`/fill ${fx - 4} ${fy} ${fz - 4} ${fx + 4} ${fy + 3} ${fz + 4} air`); await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5}`, 600)
  c.got.inventory_slot = []
  await run('/item replace entity BedPlug hotbar.0 with minecraft:iron_boots', 400)
  c.queue('mob_equipment', { runtime_entity_id: rid, item: inSlot(0), slot: 0, selected_slot: 0, window_id: 'inventory' }); await sleep(300)
  c.got.inventory_slot = []
  const said = (await run('/enchant BedPlug runes:leap 3', 500)).join(' ').replace(/§./g, '')
  const boots = written(inSlot(0))
  check('a Bedrock player reads the name of a plugin\'s enchantment on an item, which shimmers', /Leap III/.test(said) && /"Lore":.*Leap III/.test(boots) && /"ench":/.test(boots), short([said, boots]))

  // Higher jumps come as Jump Boost, and with a real one on top.
  const jumps = () => (c.got.mob_effect || []).filter(e => e.effect_id === 8).map(e => [e.event_id, e.event_id === 'remove' ? 0 : e.amplifier])
  c.got.mob_effect = []
  await run('/item replace entity @s armor.feet with minecraft:iron_boots[enchantments={"runes:leap":3}]', 500)
  const worn = jumps(); c.got.mob_effect = []
  await run('/effect give @s jump_boost 60 0', 400)
  const both = jumps(); c.got.mob_effect = []
  await run('/effect clear @s', 400)
  const one = jumps(); c.got.mob_effect = []
  await run('/item replace entity @s armor.feet with air', 500)
  check('boots with Leap III have them jump higher, by itself and with Jump Boost', short([worn, both, one, jumps()]) === '[[["add",2]],[["add",3]],[["update",2]],[["remove",0]]]', short([worn, both, one, jumps()]))

  // Whoever dies with them on has a new body, which jumps as usual.
  await run('/item replace entity @s armor.feet with minecraft:iron_boots[enchantments={"runes:leap":3}]', 500)
  await run('/kill @s', 700)
  c.got.mob_effect = []
  c.queue('respawn', { position: { x: 0, y: 0, z: 0 }, state: 2, runtime_entity_id: rid })
  c.queue('player_action', { runtime_entity_id: rid, action: 'respawn', position: { x: 0, y: 0, z: 0 }, result_position: { x: 0, y: 0, z: 0 }, face: 0 })
  await sleep(900)
  const born = jumps().filter(j => j[0] !== 'remove'); c.got.mob_effect = []
  await run('/effect give @s jump_boost 60 0', 400)
  check('and no longer once they died and lost the boots', !born.length && short(jumps()) === '[["add",0]]', short([born, jumps()]))
  await run('/effect clear @s'); await run(`/kill @e[type=item,x=${fx},y=${fy},z=${fz},distance=..40]`); await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5}`, 600)

  // A wand at an enchanting table.
  await run('/clear'); await run(`/setblock ${spot} minecraft:enchanting_table`)
  for (let i = 0; i < 4; i++) { input(c, { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, { yaw: 0, head_yaw: 0, pitch: 29 }); await sleep(50) }
  c.got.inventory_slot = []
  await run('/item replace entity BedPlug hotbar.0 with runes:wand'); await run('/item replace entity BedPlug hotbar.1 with minecraft:lapis_lazuli 9', 500)
  const held = [0, 1].map(i => inSlot(i).stack_id || 0)
  c.got.container_open = []; c.got.player_enchant_options = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: at, face: 2, hotbar_slot: 8, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } },
      player_pos: { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, click_pos: { x: 0.5, y: 0.5, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(800)
  const w = (c.got.container_open || [])[0]
  const place = (n, count, container, s) => request([{ type_id: 'place', legacy_type_id: 1, count, source: slot('hotbar', n, held[n]), destination: slot(container, s, 0) }])
  const a = idIn(await place(0, 1, 'enchanting_input', 14), 'enchanting_input', 14), b = idIn(await place(1, 9, 'enchanting_lapis', 15), 'enchanting_lapis', 15)
  await sleep(300)
  const offers = (c.got.player_enchant_options || []).filter(p => p.options.length > 0).pop()
  const last = offers && offers.options[offers.options.length - 1]
  const zig = v => v >= 0 ? v * 2 : -v * 2 - 1
  const r = last && await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: zig(last.option_id), times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('enchanting_input', 14, a) },
    { type_id: 'place', legacy_type_id: 1, count: 1, source: slot('creative_output', 50, 0), destination: slot('enchanting_input', 14, 0) }])
  if (w) { c.queue('container_close', { window_id: w.window_id, window_type: w.window_type, server: false }); await sleep(500) }
  const inv = (await run('/data get entity @s Inventory', 600)).join(' ').replace(/§./g, '')
  check('an enchanting table gives a wand the enchantment that is for it alone', w && a && b && r && r.status === 'ok' && /"runes:echo": [1-4]/.test(inv), short([!!w, a, b, offers && offers.options.map(o => o.cost), r && r.status, inv]))
  await run(`/setblock ${spot} air`); await run('/clear'); await run('/gamemode creative'); await run('/experience set BedPlug 0 levels')
}

// Liquids of a plugin's own (API 0.75), with the vats plugin: how high each state of one is drawn
// and that one swims in it, its bucket, and what acid and honey do.
async function vats(c, run, pack, eye, start) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const rid = BigInt(start.runtime_entity_id), fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  await run('/clear'); await run('/gamemode creative'); await run('/gamerule natural_health_regeneration false')
  const clean = async () => { await run(`/fill ${fx - 6} ${fy} ${fz - 6} ${fx + 6} ${fy + 3} ${fz + 6} air`, 150); await run(`/fill ${fx - 6} ${fy - 3} ${fz - 6} ${fx + 6} ${fy - 1} ${fz + 6} stone`, 250) }
  await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5}`, 500); await clean()

  // The definition, and the pack's boxes: each level has the height of what is left of it.
  const files = unzip(Buffer.concat(pack.all[0].chunks.map(p => Buffer.from(p.payload))))
  const defs = ['honey', 'acid'].map(n => (start.block_properties || []).find(b => b.name === 'vats:' + n)).map(d => d ? plain(d.state) : {})
  const tall = b => l => {
    const parts = [b.components, ...(b.permutations || []).filter(p => p.condition.split(' || ').includes(`query.block_state('flint:level') == '${l}'`)).map(p => p.components)]
    const g = parts.map(p => p && p['minecraft:geometry']).filter(Boolean).pop().identifier
    return JSON.parse(files[`models/blocks/${g.replace('geometry.', '')}.geo.json`])['minecraft:geometry'][0].bones[0].cubes[0].size[1]
  }
  const levels = [...Array(10).keys()]
  let heights = []
  try { heights = defs.map(b => levels.map(tall(b)).map(h => Math.round(h * 10) / 10)) } catch (e) { heights = [e.message] }
  const want = levels.map(l => l === 0 ? 14.5 : l > 7 ? 16 : Math.round((8 - l) * 160 / 9) / 10)
  const open = defs.map(b => ['collision_box', 'selection_box'].map(k => ((b.components || {})['minecraft:' + k] || {}).enabled))
  check('a liquid is as high as its level says, and nobody bumps into it', short(heights) === short([want, want]) && short(open) === '[[0,0],[0,0]]', short([heights, open]))

  // In the world: the block, with water in it where it is deep.
  const at = { x: fx + 2, y: fy, z: fz }, spot = `${at.x} ${at.y} ${at.z}`
  const layer = n => (c.got.update_block || []).filter(p => p.position.x === at.x && p.position.y === at.y && p.position.z === at.z && p.layer === n).map(p => p.block_runtime_id >>> 0)
  const air = blockHash('minecraft:air') >>> 0, wrong = []
  for (const l of levels) {
    await run(`/setblock ${spot} minecraft:air strict`, 120); c.got.update_block = []
    await run(`/setblock ${spot} vats:honey[level=${l}] strict`, 200)
    const got = [layer(0).pop(), layer(1).pop()], wet = got[1] !== undefined && got[1] !== air
    if (got[0] !== blockHashStates('vats:honey', { 'flint:level': String(l) }) >>> 0 || wet !== (l === 0 || l === 9)) wrong.push([l, got])
  }
  check('a Bedrock player is sent each level of it, with water inside where it is deep', !wrong.length, short(wrong))
  await clean()

  // Its bucket: poured out on the ground, and filled again.
  const inSlot = i => ((c.got.inventory_slot || []).filter(p => p.slot === i && p.item && p.item.network_id).pop() || { item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } } }).item
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || [], id = n => (reg.find(e => e.name === n) || {}).runtime_id
  const here = { x: fx + 0.5, y: eye.y, z: fz + 0.5 }
  const face = async pitch => { for (let i = 0; i < 5; i++) { input(c, here, { yaw: 0, head_yaw: 0, pitch }); await sleep(50) } }
  const click = async item => {
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_air', trigger_type: 'player_input', block_position: { x: 0, y: 0, z: 0 }, face: 255, hotbar_slot: 0, hand: 'main_hand',
        held_item: item, player_pos: here, click_pos: { x: 0, y: 0, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(600)
  }
  await run('/gamemode survival'); c.got.inventory_slot = []
  await run('/item replace entity BedPlug hotbar.0 with vats:honey', 400)
  c.queue('mob_equipment', { runtime_entity_id: rid, item: inSlot(0), slot: 0, selected_slot: 0, window_id: 'inventory' }); await sleep(300)
  const full = inSlot(0).network_id === id('vats:honey')
  await face(39)   // (two blocks to the south of its feet)
  const pool = `${fx} ${fy} ${fz + 2}`, there = async b => (await run(`/execute if block ${pool} ${b}`, 300)).some(t => t.includes('Test passed'))
  const first = inSlot(0); c.got.inventory_slot = []; await click(first)
  const poured = await there('vats:honey[level=0]'), empty = inSlot(0).network_id === id('minecraft:bucket'), held = inSlot(0)
  c.got.inventory_slot = []; await click(held)
  const taken = !await there('vats:honey[level=0]') && inSlot(0).network_id === id('vats:honey')
  check('a Bedrock player pours a bucket of it out and fills it again', full && poured && empty && taken, short([full, poured, empty, taken]))
  await run('/clear'); await run('/gamemode creative'); await clean()

  // Two vats in the ground.
  for (const [dx, liquid] of [[-3, 'acid'], [3, 'honey']]) await run(`/fill ${fx + dx} ${fy - 3} ${fz} ${fx + dx} ${fy - 1} ${fz} vats:${liquid}`)
  const health = async () => Number((/(-?[\d.]+)f/.exec((await run('/data get entity @s Health', 300)).join(' ').replace(/§./g, '')) || [])[1])
  await run('/effect give @s instant_health 1 5', 300); await run('/gamemode survival', 300)
  const before = await health(); c.got.mob_effect = []
  await run(`/tp BedPlug ${fx - 2.5} ${fy - 3} ${fz + 0.5}`, 1200)
  const hurt = await health()
  await run(`/tp BedPlug ${fx + 3.5} ${fy - 3} ${fz + 0.5}`, 900)
  const effects = [...new Set((c.got.mob_effect || []).filter(e => e.event_id !== 'remove').map(e => e.effect_id))].sort((a, b) => a - b)
  await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5}`, 500); await run('/gamemode creative')
  check('acid hurts a Bedrock player, and honey holds on to them and heals', before === 20 && hurt < 20 && hurt >= 6 && effects.includes(2) && effects.includes(10), short([before, hurt, effects]))
  await clean(); await run(`/fill ${fx - 6} ${fy - 1} ${fz - 6} ${fx + 6} ${fy - 1} ${fz + 6} grass_block`); await run('/effect clear @s'); await run('/effect give @s instant_health 1 5'); await run('/gamerule natural_health_regeneration true')
}

// What hangs and what one climbs, of a plugin (API 0.76), with the rigging plugin: how each is drawn,
// that one climbs in two of them, their sounds, and that a player's rope and gauge work.
async function rigging(c, run, pack, eye, start) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const rid = BigInt(start.runtime_entity_id), fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  await run('/clear'); await run('/gamemode creative')
  const clean = async () => { await run(`/fill ${fx - 6} ${fy} ${fz - 6} ${fx + 6} ${fy + 5} ${fz + 6} air`, 250); await run('/kill @e[type=item]') }
  await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5}`, 500); await clean()

  // The definitions, and the pack's geometry for each way they hang.
  const files = unzip(Buffer.concat(pack.all[0].chunks.map(p => Buffer.from(p.payload))))
  const names = ['rope', 'iron_ladder', 'ember_lantern', 'gauge']
  const defs = names.map(n => (start.block_properties || []).find(b => b.name === 'rigging:' + n)).map(d => d ? plain(d.state) : {})
  const looks = (b, state) => {
    const met = t => { const m = /^\(*query\.block_state\('([\w:]+)'\) == '(\w+)'\)*$/.exec(t.trim()); if (!m) throw new Error('condition ' + t); return state[m[1]] === m[2] }
    const parts = [b.components, ...(b.permutations || []).filter(p => p.condition.split('&&').every(t => t.split('||').some(met))).map(p => p.components)]
    const last = k => parts.map(p => p && p['minecraft:' + k]).filter(Boolean).pop() || {}
    const turn = last('transformation'), g = last('geometry').identifier
    return [g.replace('geometry.', ''), [turn.RX || 0, turn.RY || 0, turn.RZ || 0], Object.entries(last('material_instances').materials || {}).map(([k, m]) => k + '=' + m.texture).sort().join()]
  }
  let got = []
  try {
    got = [...['y', 'x', 'z'].map(axis => looks(defs[0], { 'flint:axis': axis })), ...['north', 'east'].map(facing => looks(defs[1], { 'flint:facing': facing })),
      ...['true', 'false'].map(hanging => looks(defs[2], { 'flint:hanging': hanging })), ...['empty', 'full'].map(level => looks(defs[3], { 'flint:facing': 'north', 'flint:level': level }))]
  } catch (e) { got = [e.message] }
  check('a rope, a ladder, a lantern and a gauge have a geometry for each way they hang', got.map(g => g[0]).join() === 'flint_chain,flint_chain,flint_chain,flint_ladder,flint_ladder,flint_lanternhanging,flint_lantern,flint_panel,flint_panel' &&
    got.every(g => files[`models/blocks/${g[0]}.geo.json`]) && new Set(got.slice(0, 3).map(g => short(g[1]))).size === 3 && short(got[3][1]) !== short(got[4][1]) && got[7][2] !== got[8][2], short(got))
  const climbs = defs.map(b => (b.components || {})['minecraft:climbable'])
  const asked = [((pack.stack || {}).experiments), start.experiments].map(l => (l || []).filter(e => e.enabled).map(e => e.name).join())
  check('one climbs in the rope and on the ladder, by a component Mojang calls experimental', climbs.map(x => !!x).join() === 'true,true,false,false' && climbs[0].can_climb === 1 && asked.every(a => a.includes('upcoming_creator_features')), short([climbs, asked]))
  const sounds = JSON.parse(files['sounds.json'] || '{}'), kinds = JSON.parse(files['blocks.json'] || '{}')
  const rope = ((sounds.block_sounds || {})['rigging:rope'] || {}).events || {}, steps = (((sounds.interactive_sounds || {}).block_sounds || {})['rigging:rope'] || {}).events || {}
  const say = e => typeof e === 'string' ? e : e && (e.sound || (e.sounds || []).join())
  check('the rope has its own sounds, and the ladder those of metal', say(rope.break) === 'rigging.creak' && say(rope.place) === 'rigging.creak' && /cloth|wool/.test(say(steps.step) || '') && (kinds['rigging:rope'] || {}).sound === 'rigging:rope' && ['metal', 'iron'].includes((kinds['rigging:iron_ladder'] || {}).sound), short([rope, steps, kinds]))

  // By hand: a rope under a beam, let down with more of it, and a gauge on a chest.
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const at = { x: fx + 2, y: fy + 3, z: fz }, dy = n => ({ ...at, y: at.y + n })
  const hold = async item => {
    c.got.inventory_slot = []
    await run(`/item replace entity BedPlug hotbar.0 with rigging:${item} 8`, 400)
    const want = (reg.find(e => e.name === 'rigging:' + item) || {}).runtime_id, slot = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === want).pop()
    if (slot) { c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: 0, selected_slot: 0, window_id: 'inventory' }); await sleep(250) }
    return slot && slot.item
  }
  const click = async (item, pos, face, how = {}) => {
    for (let i = 0; i < 4; i++) { input(c, { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, { yaw: -90, head_yaw: -90, pitch: 0, ...how }); await sleep(50) }
    c.got.update_block = []; c.got.play_sound = []
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: pos, face, hotbar_slot: 0, hand: 'main_hand',
        held_item: item, player_pos: { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, click_pos: { x: 0.5, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(500)
  }
  const ids = pos => (c.got.update_block || []).filter(p => p.position.x === pos.x && p.position.y === pos.y && p.position.z === pos.z && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  const there = async (pos, b) => (await run(`/execute if block ${pos.x} ${pos.y} ${pos.z} ${b}`, 250)).some(t => t.includes('Test passed'))
  const id = (name, s) => blockHashStates('rigging:' + name, Object.fromEntries(Object.entries(s).map(([k, v]) => ['flint:' + k, v]))) >>> 0
  await run(`/setblock ${at.x} ${at.y} ${at.z} oak_planks`)
  let item = await hold('rope'), steps2 = []
  if (item) {
    await click(item, at, 0); steps2.push(ids(dy(-1)).pop() === id('rope', { axis: 'y' }), await there(dy(-1), 'rigging:rope[axis=y]'))
    await click(item, dy(-1), 4); steps2.push(ids(dy(-2)).pop() === id('rope', { axis: 'y' }), (c.got.play_sound || []).some(p => p.name === 'rigging.creak'), await there({ ...dy(-1), x: at.x - 1 }, 'air'))
  }
  check('a Bedrock player hangs up a rope and lets it down with another', steps2.length === 5 && steps2.every(Boolean), short([!!item, steps2]))
  await run(`/setblock ${at.x} ${at.y - 1} ${at.z} air`); await clean()
  const chest = { x: fx + 2, y: fy, z: fz }, gauge = { ...chest, x: chest.x - 1 }
  await run(`/setblock ${chest.x} ${chest.y} ${chest.z} chest[facing=west]`)
  item = await hold('gauge')
  if (item) await click(item, chest, 4, { input_data: ['vertical_collision', 'sneaking', 'sneak_down'] })
  const hung = [ids(gauge).pop() === id('gauge', { facing: 'west', level: 'empty' }), await there(gauge, 'rigging:gauge[facing=west,level=empty]')]
  c.got.update_block = []
  for (const i of [0, 1]) await run(`/item replace block ${chest.x} ${chest.y} ${chest.z} container.${i} with dirt`, 100)
  await sleep(900)
  hung.push(ids(gauge).pop() === id('gauge', { facing: 'west', level: 'some' }))
  await run(`/setblock ${chest.x} ${chest.y} ${chest.z} air`, 400); hung.push(await there(gauge, 'air'))
  check('and hangs a gauge on a chest, which shows what is in it and drops with it', !!item && hung.every(Boolean), short([!!item, hung, ids(gauge), id('gauge', { facing: 'west', level: 'some' })]))
  await clean(); await run('/clear')
}

// A button, a lever and a torch of a plugin (API 0.112), of the rigging plugin too: how each is drawn on
// a floor, a wall and a ceiling, and that a player presses, pulls and puts them out.
async function fixings(c, run, pack, eye, start) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const rid = BigInt(start.runtime_entity_id), fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  await run('/clear'); await run('/gamemode creative')
  const clean = async () => { await run(`/fill ${fx - 6} ${fy} ${fz - 6} ${fx + 6} ${fy + 5} ${fz + 6} air`, 250); await run('/kill @e[type=item]') }
  await run(`/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5}`, 500); await clean()
  const files = unzip(Buffer.concat(pack.all[0].chunks.map(p => Buffer.from(p.payload))))
  const def = n => { const d = (start.block_properties || []).find(b => b.name === 'rigging:' + n); return d ? plain(d.state) : {} }
  const looks = (b, state) => {
    const met = t => { const m = /^\(*query\.block_state\('([\w:]+)'\) == '(\w+)'\)*$/.exec(t.trim()); if (!m) throw new Error('condition ' + t); return state[m[1]] === m[2] }
    const parts = [b.components, ...(b.permutations || []).filter(p => p.condition.split('&&').every(met)).map(p => p.components)]
    const last = k => parts.map(p => p && p['minecraft:' + k]).filter(Boolean).pop() || {}
    const s = last('selection_box')
    return [last('geometry').identifier.replace('geometry.flint_', ''), last('transformation').RY || 0, plain(s.origin).join(), plain(s.size).join(), Object.values(last('material_instances').materials || {}).map(m => m.texture).sort().join(), last('light_emission').emission || 0]
  }
  const all = (face, facing, powered) => ({ 'flint:face': face, 'flint:facing': facing, 'flint:powered': powered })
  let got = [], solid = []
  try {
    const [button, pin, light] = ['brass_button', 'belaying_pin', 'signal_light'].map(def)
    solid = [button, pin, light].map(b => b.components['minecraft:collision_box'].enabled)
    got = [looks(button, all('floor', 'north', 'false')), looks(button, all('wall', 'east', 'true')), looks(pin, all('ceiling', 'south', 'false')), looks(pin, all('floor', 'west', 'true')),
      looks(light, { 'flint:facing': 'up', 'flint:lit': 'true' }), looks(light, { 'flint:facing': 'south', 'flint:lit': 'false' })]
  } catch (e) { got = [[e.message]] }
  check('a button, a lever and a torch have a geometry for each thing they are on', got.map(g => g.slice(0, 2).join(' ')).join() === 'button 0,buttonpressedwall 3,leverceiling 0,leveron 1,torch 0,torchleaning 2' &&
    got.every(g => files[`models/blocks/flint_${g[0]}.geo.json`]) && files['models/blocks/flint_buttonitem.geo.json'] && !solid.some(Boolean) && got[1][3] === '6,4,1' && got[4][4] !== got[5][4] && got[4][5] === 14 && got[5][5] === 0, short([got, solid]))

  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const click = async (item, pos, face) => {
    for (let i = 0; i < 4; i++) { input(c, { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, { yaw: -90, head_yaw: -90, pitch: 0 }); await sleep(50) }
    c.got.update_block = []; c.got.play_sound = []; c.got.level_sound_event = []
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: pos, face, hotbar_slot: 0, hand: 'main_hand',
        held_item: item || { network_id: 0 }, player_pos: { x: fx + 0.5, y: eye.y, z: fz + 0.5 }, click_pos: { x: 0.5, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(400)
  }
  const ids = pos => (c.got.update_block || []).filter(p => p.position.x === pos.x && p.position.y === pos.y && p.position.z === pos.z && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  const id = (name, s) => blockHashStates('rigging:' + name, Object.fromEntries(Object.entries(s).map(([k, v]) => ['flint:' + k, v]))) >>> 0
  const there = async (pos, b) => (await run(`/execute if block ${pos.x} ${pos.y} ${pos.z} ${b}`, 250)).some(t => t.includes('Test passed'))
  const wall = { x: fx + 2, y: fy + 1, z: fz }, on = { ...wall, x: wall.x - 1 }, lamp = { ...wall, x: wall.x + 1 }
  await run(`/setblock ${wall.x} ${wall.y} ${wall.z} stone`); await run(`/setblock ${lamp.x} ${lamp.y} ${lamp.z} redstone_lamp`)
  const put = async name => {
    await run(`/setblock ${on.x} ${on.y} ${on.z} air`); c.got.inventory_slot = []
    await run(`/item replace entity BedPlug hotbar.0 with rigging:${name}`, 400)
    const want = (reg.find(e => e.name === 'rigging:' + name) || {}).runtime_id, slot = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id === want).pop()
    if (!slot) return false
    c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: 0, selected_slot: 0, window_id: 'inventory' }); await sleep(250)
    await click(slot.item, wall, 4); const told = ids(on)
    await run('/clear', 300); c.queue('mob_equipment', { runtime_entity_id: rid, item: { network_id: 0 }, slot: 0, selected_slot: 0, window_id: 'inventory' }); await sleep(200)
    return told.pop()
  }
  const west = powered => ({ face: 'wall', facing: 'west', powered })
  const first = await put('brass_button'); await click(null, on, 4)
  const did = [first === id('brass_button', west('false')), ids(on).pop() === id('brass_button', west('true')), await there(lamp, 'redstone_lamp[lit=true]'), (c.got.play_sound || []).some(p => p.name === 'block.bell.hit')]
  await sleep(900); did.push(ids(on).pop() === id('brass_button', west('false')))
  check('a Bedrock player puts a button on a wall and presses it, and it comes out again', did.every(Boolean), short([did, (c.got.play_sound || []).map(p => p.name), (c.got.level_sound_event || []).map(p => p.sound_id || p.sound)]))
  const lever = await put('belaying_pin'); await click(null, on, 4); const pulled = [lever === id('belaying_pin', west('false')), ids(on).pop() === id('belaying_pin', west('true'))]
  await click(null, on, 4); pulled.push(ids(on).pop() === id('belaying_pin', west('false')))
  check('pulls a lever and puts it back', pulled.every(Boolean), short(pulled))
  const torch = await put('signal_light'), burns = lit => id('signal_light', { facing: 'west', lit })
  const light = [torch === burns('true')]
  // It flickers by itself, where its flame is, until it is put out.
  const givenOff = async ms => {
    c.got.spawn_particle_effect = []; await sleep(ms); const at = {}
    for (const p of c.got.spawn_particle_effect || []) (at[['x', 'y', 'z'].map(k => p.position[k].toFixed(2)).join(' ')] ||= new Set()).add(p.particle_name)
    return Object.entries(at).map(([k, v]) => [k, [...v].sort()])
  }
  const burning = await givenOff(5000), flame = [on.x + 0.77, on.y + 0.92, on.z + 0.5].map(v => v.toFixed(2)).join(' ')
  await click(null, on, 4); light.push(ids(on).pop() === burns('false')); const out = await givenOff(2000)
  check('a torch flickers by itself while it burns', burning.length === 1 && burning[0][0] === flame && burning[0][1].length === 2 && !out.length, short([flame, burning, out]))
  await click(null, on, 4); light.push(ids(on).pop() === burns('true'))
  await run(`/setblock ${wall.x} ${wall.y} ${wall.z} air`, 400); light.push(await there(on, 'air'))
  check('puts a torch out and lights it again, and it drops with its wall', light.every(Boolean), short(light))
  await clean(); await run('/clear')
}

// The example written in JavaScript (plugin-sdk/js/examples/fortune): its cookie is eaten and the
// paper in it read a second later, and it waits for the answer to a form.
async function fortune(c, run, eye, rid) {
  const texts = () => (c.got.text || []).map(t => t.message || '')
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  await run('/gamemode survival'); await run('/clear')
  const cookie = reg.find(e => e.name === 'fortune:cookie')
  c.got.inventory_slot = []
  await run('/fortune', 700)
  const slot = (c.got.inventory_slot || []).filter(p => cookie && p.item && p.item.network_id === cookie.runtime_id).pop()
  check('a plugin in JavaScript hands out its own item', slot && slot.item.count === 4, short(slot && slot.item))
  if (!slot) return
  c.queue('mob_equipment', { runtime_entity_id: rid, item: slot.item, slot: slot.slot, selected_slot: slot.slot, window_id: 'inventory' })
  await sleep(200)
  c.got.text = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_air', trigger_type: 'player_input', block_position: { x: 0, y: 0, z: 0 }, face: 255, hotbar_slot: slot.slot, hand: 'main_hand',
      held_item: slot.item, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(1100)
  const early = texts().filter(t => t.startsWith('§o'))
  await sleep(1400)
  const late = texts().filter(t => t.startsWith('§o'))
  const left = await run('/clear BedPlug fortune:cookie 0')
  check('whoever eats it reads their fortune a second later', left.some(t => t.includes('Found 3 matching')) && !early.length && late.length === 1, short([left, early, late]))
  c.got.modal_form_request = []
  await run('/fortune write', 600)
  const asked = (c.got.modal_form_request || []).pop()
  const form = asked ? JSON.parse(asked.data) : {}
  c.got.text = []
  if (asked) c.queue('modal_form_response', { form_id: asked.form_id, has_response_data: true, data: '["You will dig up a bed.",false]\n', has_cancel_reason: false })
  await sleep(500)
  check('it waits for the answer to a form', form.title === 'A new fortune' && texts().includes('§6Somebody will find it in a cookie.'), short([form, texts()]))
  await run('/gamemode creative'); await run('/clear')
}

// The example written in Python (plugin-sdk/python/examples/quiz): a question in the chat whose
// answer it waits for, a trophy for it, and a question of one's own on a form.
async function quiz(c, run, chat) {
  const texts = () => (c.got.text || []).map(t => t.message || '')
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const trophy = reg.find(e => e.name === 'quiz:trophy')
  const file = process.env.FLINT_QUIZ || require('path').join(__dirname, '../../plugin-sdk/python/examples/quiz/questions.txt')
  const known = new Map(fs.readFileSync(file, 'utf8').trim().split('\n').map(line => line.split('|').map(part => part.trim())).map(([q, ...a]) => [q, a]))
  known.set('Who asks here?', ['a robot', 'robot'])
  await run('/clear BedPlug quiz:trophy')
  c.got.inventory_slot = []
  const asked = ((await run('/quiz', 600)).find(t => t.startsWith('§eQuiz: ')) || '').slice(8)
  const answers = known.get(asked) || ['?']
  const early = (await chat('no idea, really')).filter(t => t.includes('knew'))
  const late = (await chat(answers[answers.length - 1].toUpperCase())).filter(t => t.includes('knew'))
  const slot = (c.got.inventory_slot || []).filter(p => trophy && p.item && p.item.network_id === trophy.runtime_id).pop()
  check('a plugin in Python hears the right answer and gives its trophy', known.has(asked) && !early.length && late.length === 1 && late[0] === `§6BedPlug§r knew it: ${answers[0]}` && slot && slot.item.count === 1,
    short([asked, early, late, slot && slot.item]))
  c.got.modal_form_request = []
  await run('/quiz add', 600)
  const form = (c.got.modal_form_request || []).pop()
  const shown = form ? JSON.parse(form.data) : {}
  c.got.text = []
  if (form) c.queue('modal_form_response', { form_id: form.form_id, has_response_data: true, data: '["Who asks here?","A robot, robot"]\n', has_cancel_reason: false })
  await sleep(500)
  check('its form takes a question', shown.title === 'A new question' && (shown.content || []).length === 2 && texts().includes('§aIt will be asked.'), short([shown, texts()]))
  await run('/clear BedPlug quiz:trophy')
}

// What only one player sees (API 0.61), with the hunt plugin: gold that is not there, and words.
async function hunt(c, run, eye, me) {
  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  const spots = [[0, 4], [4, 1], [3, -4], [-3, -4], [-4, 1]].map(([x, z]) => ({ x: fx + x, y: fy, z: fz + z }))
  const gold = blockHash('minecraft:gold_block'), air = blockHash('minecraft:air')
  // What each place was last said to hold.
  const at = (s, up) => (c.got.update_block || []).filter(p => (p.layer || 0) === 0 && p.position.x === s.x && p.position.y === s.y + up && p.position.z === s.z).map(p => p.block_runtime_id >>> 0).pop()
  const shown = () => spots.map(s => at(s, 0)), over = () => spots.map(s => at(s, 1))
  const lamp = blockHash('minecraft:light_block_10')
  // The words over the middle: a text display, which Bedrock is sent as a shape with text.
  const words = () => (c.got.shapes || []).flatMap(t => t.match(/\d blocks? of gold to find/g) || [])
  const clear = () => { for (const n of ['update_block', 'add_entity', 'shapes', 'remove_entity']) c.got[n] = [] }
  const none = { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }
  const hit = async at => {
    input(c, eye, { block_action: [{ action: 'start_break', position: at, face: 1 }] })
    for (let i = 0; i < 6; i++) { input(c, eye); await sleep(50) }
    await sleep(200)
  }
  const home = `/tp BedPlug ${fx + 0.5} ${fy} ${fz + 0.5}`
  await run('/gamemode creative'); await run('/clear'); await run(`/fill ${fx - 5} ${fy} ${fz - 5} ${fx + 5} ${fy + 2} ${fz + 5} air`); await run(home, 600)
  for (let i = 0; i < 4; i++) { input(c, eye); await sleep(50) }
  clear()
  let r = await run('/hunt', 700)
  const first = shown(), read = words(), lit = over()
  const real = await run(`/execute if block ${spots[0].x} ${fy} ${spots[0].z} minecraft:air`)
  check('/hunt shows a Bedrock player blocks that are not there', first.every(s => s === gold) && real.some(t => t.includes('Test passed')), short([r, first, gold, real]))
  check('each with a light over it', lit.every(s => s === lamp), short([lit, lamp]))
  check('and words that float for them', read.includes('5 blocks of gold to find'), short([read, c.got.add_entity]))

  // Away, to where the game forgets it all, and back.
  await run('/tp BedPlug 2300 100 2300', 1500); clear()
  await run(home, 2000)
  // (The words went with their chunk. The next find puts them up again.)
  const back = shown(), again = words(), still = over()
  check('the gold is still there on Bedrock for who comes back', back.every(s => s === gold) && still.every(s => s === lamp) && !again.length, short([back, still, again]))
  for (let i = 0; i < 6; i++) { input(c, eye); await sleep(50) }

  await run(`/setblock ${spots[1].x} ${fy} ${spots[1].z} minecraft:oak_planks`)
  clear()
  await hit(spots[0])
  const one = shown()[0], left = words(), dark = over()
  await hit(spots[1])
  const two = shown()[1]
  const whole = [await run(`/execute if block ${spots[0].x} ${fy - 1} ${spots[0].z} minecraft:grass_block`), await run(`/execute if block ${spots[1].x} ${fy} ${spots[1].z} minecraft:oak_planks`)]
  check('its light goes out, and the others stay', dark[0] === air && dark.slice(1).every(s => s === undefined), short(dark))
  check('a hit finds one, and the real blocks stay', one === air && two === blockHash('minecraft:oak_planks') && left.includes('4 blocks of gold to find') && whole.every(w => w.some(t => t.includes('Test passed'))),
    short([one, two, left, whole]))
  // The other button (a tap) finds one too.
  clear()
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: spots[2], face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: none, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(500)
  const tapped = [shown()[2], words()]
  check('a tap finds one too', tapped[0] === air && tapped[1].includes('2 blocks of gold to find'), short(tapped))
  await hit(spots[3])
  c.got.text = []; clear()
  await hit(spots[4])
  const said = (c.got.text || []).map(t => t.message), gone = (c.got.remove_entity || []).length
  r = await run('/clear BedPlug minecraft:gold_ingot 0')
  check('who has found all is told so on Bedrock', said.some(t => t.includes('You have found all the gold!')) && gone >= 1 && r.some(t => t.includes('Found 1 ')), short([said, gone, r]))
  await run(`/setblock ${spots[1].x} ${fy} ${spots[1].z} air`); await run('/clear')
}

// Worlds made and thrown away while everybody plays (API 0.46), with the arena plugin. For
// the game they look like the overworld, so going there leads through another dimension.
async function worlds(c, run) {
  const went = () => (c.got.change_dimension || []).map(p => p.dimension)
  const go = async (cmd, n) => {
    c.got.change_dimension = []; c.got.level_chunk = []
    const said = await run(cmd)
    for (let i = 0; i < 80 && went().length < n; i++) await sleep(100)
    await sleep(2000)
    const last = (c.got.change_dimension || []).slice(-1)[0]
    const near = new Set((c.got.level_chunk || []).filter(k => k.sub_chunk_count !== 0 && Math.abs(k.x) <= 2 && Math.abs(k.z) <= 2).map(k => k.x + ' ' + k.z))
    return { ways: went(), at: last && last.position, near: near.size, said }
  }
  const is = async (test) => (await run('/execute ' + test)).some(t => t.includes('Test passed'))
  const inWorld = id => is(`if dimension ${id}`)
  await run('/gamemode creative'); await run('/tp BedPlug 30.5 -60 30.5', 800)
  let g = await go('/arena', 2)
  check('a Bedrock player goes into a world that was made on the spot', short(g.ways) === '[2,0]' && g.at && Math.abs(g.at.x - 0.5) < 0.6 && Math.abs(g.at.y - 65) < 2 && await inWorld('arena:arena'), short(g))
  check('with a floor of glass, and its chunks', await is('if block 0 64 0 glass') && await is('if block 0 -64 0 air') && g.near > 8, short(g))
  g = await go('/leave', 2)
  check('/leave brings them back', short(g.ways) === '[2,0]' && await is('positioned 30.5 -60 30.5 if entity @s[distance=..1]'), short(g))
  await go('/arena', 2)
  await run('/setblock 3 65 3 gold_block')
  g = await go('/arena new', 4)
  check('/arena new on Bedrock: out of the old one and into the new', short(g.ways) === '[2,0,2,0]' && await inWorld('arena:arena') && await is('if block 3 65 3 air') && await is('if block 0 64 0 glass'), short(g))
  // A match in a copy of the arena, and the arena as it was afterwards.
  await run('/setblock 3 65 3 gold_block')
  c.got.set_display_objective = []; c.got.set_score = []
  g = await go('/match', 2)
  const copied = await is('if block 3 65 3 gold_block') && await is('if block 0 64 0 glass')
  const side = (c.got.set_display_objective || []).map(p => [p.display_slot, p.objective_name, p.display_name])
  const score = (c.got.set_score || []).flatMap(p => p.entries).map(e => [e.objective_name, e.score])
  check('/match goes on in a copy of the arena', short(g.ways) === '[2,0]' && await inWorld('arena:match-1') && copied && g.near > 8, short([g, copied]))
  check('with a count at the side of the screen', side.some(s => short(s) === '["sidebar","arena.kills","§6Kills"]') && score.some(s => short(s) === '["arena.kills",0]'), short([side, score]))
  await run('/setblock 3 65 3 air')
  g = await go('/match end', 2)
  const over = await inWorld('minecraft:overworld')
  await go('/arena', 2)
  check('/match end leaves the arena as it was', short(g.ways) === '[2,0]' && over && g.said.some(t => t.includes('Nobody wins, 0 to 0')) && await inWorld('arena:arena') && await is('if block 3 65 3 gold_block'), short(g))
  g = await go('/wild 7', 2)
  check('a world with land on Bedrock', short(g.ways) === '[2,0]' && await inWorld('arena:wild') && await is('if block 0 -64 0 bedrock') && g.near > 8, short(g))
  g = await go('/wild end', 2)
  check('whoever is in a world that goes lands at the spawn', short(g.ways) === '[2,0]' && await inWorld('minecraft:overworld'), short(g))
}

// Names and texts in each player's own language (API 0.78), with the tongues plugin: what the pack
// holds for the game's languages, and a second player whose game is in German.
async function tongues(c, run, pack, eye) {
  const files = unzip(Buffer.concat(pack.all[0].chunks.map(p => Buffer.from(p.payload))))
  const lines = l => String(files[`texts/${l}.lang`] || '').split('\n')
  let listed = []
  try { listed = JSON.parse(files['texts/languages.json']) } catch (e) { console.log('ERR languages', e.message) }
  const has = [['en_US', 'item.tongues:phrasebook.name=Phrasebook'], ['de_DE', 'item.tongues:phrasebook.name=Sprachführer'], ['de_DE', 'tile.tongues:talking_stone.name=Sprechender Stein'],
    ['es_MX', 'tile.tongues:talking_stone.name=Piedra parlante'], ['ja_JP', 'item.tongues:phrasebook.name=Phrasebook']].filter(([l, t]) => !lines(l).includes(t))
  check('the pack names a plugin\'s things in each of the game\'s languages', listed.length === 29 && listed.every(l => files[`texts/${l}.lang`]) && !has.length, short([listed.length, has]))
  const shown = x => { const e = (((x.got.item_registry || [])[0] || {}).itemstates || []).find(i => i.name === 'tongues:phrasebook'); return e ? JSON.stringify(e.nbt, (k, v) => typeof v === 'bigint' ? String(v) : v).replace(/^.*"minecraft:display_name":/, '').slice(0, 120) : '' }
  check('the list of items has their names', /"Phrasebook"/.test(shown(c)), shown(c))

  const fx = Math.floor(eye.x), fy = Math.round(eye.y - 1.62), fz = Math.floor(eye.z)
  await run('/gamemode creative'); await run(`/fill ${fx - 3} ${fy} ${fz - 3} ${fx + 3} ${fy + 3} ${fz + 4} air`)
  const d = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedDe', raknetBackend: 'jsp-raknet', version: '1.26.70', skinData: { LanguageCode: 'de_DE' } })
  d.got = {}
  d.on('error', e => console.log('ERR', e && e.message))
  d.on('packet', des => { const n = des.data.name; (d.got[n] = d.got[n] || []).push(des.data.params) })
  await new Promise(ok => d.once('spawn', ok))
  await sleep(1200)
  const heard = () => (d.got.text || []).map(t => t.message)
  check('a player whose game is in German is welcomed in German', heard().includes('§aWillkommen, BedDe!'), short(heard()))
  check('and has items called in German', /"Sprachführer"/.test(shown(d)), shown(d))

  await run(`/tp BedDe ${fx + 0.5} ${fy} ${fz + 0.5} 0 60`, 500); await run(`/setblock ${fx} ${fy} ${fz + 1} tongues:talking_stone`)
  await run('/item replace entity BedDe hotbar.0 with tongues:phrasebook', 500)
  const at = { x: fx + 0.5, y: fy + 1.62, z: fz + 0.5 }
  for (let i = 0; i < 6; i++) { input(d, at, { pitch: 60, yaw: 0, head_yaw: 0 }); await sleep(50) }
  const what = async (...language) => {
    d.got.text = []
    d.queue('command_request', { command: ['/what', ...language].join(' '), origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    // (The first time, the plugin fetches the game's own words in that language.)
    for (let i = 0; i < 25 && heard().length < 2; i++) await sleep(400)
    return heard()
  }
  let r = await what()
  check('/what names a plugin\'s item and block in German', short(r) === short(['In deiner Hand: §bSprachführer', 'Vor dir: §bSprechender Stein']), short(r))
  await run(`/setblock ${fx} ${fy} ${fz + 1} minecraft:crafting_table`)
  for (let i = 0; i < 40; i++) { r = await what(); if (r.some(t => t.includes('Werkbank'))) break }
  check('and the game\'s own block as Mojang does', short(r) === short(['In deiner Hand: §bSprachführer', 'Vor dir: §bWerkbank']), short(r))
  d.close()
  await sleep(300)
}

// Where things come from (API 0.79), with the almanac plugin.
async function almanac(c, run) {
  const said = async (what, ms) => (await run(what, ms || 500)).map(t => t.replace(/§./g, ''))
  let r = await said('/from minecraft:saddle', 2500)
  check('/from finds the chests a saddle is in, with the chance', r[0] === 'Saddle (minecraft:saddle)' && r.some(t => /^- chests\/[a-z_/]+: [0-9.]+%$/.test(t)), short(r))
  r = await said('/loot-in blocks/stone')
  check('/loot-in tells what stone gives', short(r) === short(['minecraft:blocks/stone', '- Stone: always, if tool/can_silk_touch', '- Cobblestone: always']), short(r))
  await run('/clear')
  const grid = ['milk_bucket', 'milk_bucket', 'milk_bucket', 'sugar', 'egg', 'sugar', 'wheat', 'wheat', 'wheat']
  for (let i = 0; i < 9; i++) await run(`/item replace entity @s hotbar.${i} with minecraft:${grid[i]}`, 120)
  r = await said('/mix')
  check('/mix tells what the hotbar would make, and what stays of it', short(r) === short(['These make 1 Cake, and leave Bucket, Bucket, Bucket']), short(r))
  await run('/clear')
}

// Work on other cores (API 0.80), with the survey plugin.
async function survey(c, run) {
  const [x, z] = [4000, 4000]
  await run(`/tp @s ${x + 0.5} -60 ${z + 0.5}`, 2000)
  await run(`/fill ${x} -50 ${z} ${x + 2} -50 ${z} minecraft:diamond_ore`)
  const r = (await run('/survey 1', 2500)).map(t => t.replace(/§./g, ''))
  check('/survey counts the blocks around, on other cores', /^4,099 blocks in 4 chunks/.test(r[0]) && short(r.slice(1)) === short(['Ores: Diamond Ore 3', 'Most of it: Dirt 2,048, Bedrock 1,024, Grass Block 1,024']), short(r))
  await run(`/fill ${x} -50 ${z} ${x + 2} -50 ${z} minecraft:air`)
}

// Worlds whose land the plugin makes itself (API 0.81), with the realms plugin.
async function realms(c, run) {
  const went = () => (c.got.change_dimension || []).map(p => p.dimension)
  const go = async cmd => {
    c.got.change_dimension = []; c.got.level_chunk = []
    await run(cmd)
    for (let i = 0; i < 100 && went().length < 2; i++) await sleep(100)
    await sleep(2500)
    const chunks = (c.got.level_chunk || []).filter(k => k.sub_chunk_count !== 0 && Math.abs(k.x) <= 2 && Math.abs(k.z) <= 2)
    return [went(), new Set(chunks.map(k => k.x + ' ' + k.z)).size]
  }
  const is = async test => (await run('/execute ' + test)).some(t => t.includes('Test passed'))
  await run('/gamemode creative'); await run('/tp BedPlug 60.5 -60 30.5', 800)
  let g = await go('/realm maze')
  const maze = [await is('if dimension realms:maze'), await is('if block 0 65 0 #minecraft:leaves'), await is('if block 2 65 2 air'), await is('if biome 2 65 2 flower_forest')]
  check('a Bedrock player goes into a maze the plugin makes', short(g[0]) === '[2,0]' && g[1] > 8 && maze.every(Boolean), short([g, maze]))
  g = await go('/realm islands')
  // (One arrives on top of whatever stands there, and that can be a tree.)
  let down = 1
  while (down < 30 && !await is(`if block ~ ~-${down} ~ grass_block`)) down++
  const land = [await is('if dimension realms:islands'), down < 30, await is(`if block ~ ~-${down + 1} ~ dirt`), await is('if block 0 0 0 air')]
  check('and onto islands with the ground of their biomes', short(g[0]) === '[2,0]' && g[1] > 8 && land.every(Boolean), short([g, land]))
  // Hills with the game's caves and villages in them (API 0.102).
  g = await go('/realm wilds')
  const said = (await run('/locate structure #minecraft:village', 4000)).join(' ')
  const at = said.match(/minecraft:village_\w+.*\[(-?\d+), ~, (-?\d+)\]/)
  check('into hills with a village somewhere', short(g[0]) === '[2,0]' && await is('if dimension realms:wilds') && !!at, short([g, said]))
  if (at) {
    c.got.level_chunk = []
    await run(`/tp @s ${at[1]} 140 ${at[2]}`, 3000)
    const path = ['grass_path', 'cobblestone', 'oak_planks', 'oak_log', 'hay_block'].map(n => blockHash('minecraft:' + n) >>> 0)
    const seen = new Set()
    for (const k of (c.got.level_chunk || []).filter(k => k.sub_chunk_count > 0)) {
      const block = chunkBlocks(k)
      for (let y = 60; y < 110; y++) for (let i = 0; i < 256; i++) seen.add(block(i & 15, y, i >> 4) >>> 0)
    }
    check('which they see as they come there, with its people', path.filter(h => seen.has(h)).length > 0 && await is('if entity @e[type=villager,distance=..180]'), short([at.slice(1), path.map(h => seen.has(h))]))
  }
  g = await go('/realm home')
  check('/realm home brings them back', short(g[0]) === '[2,0]' && await is('if dimension minecraft:overworld') && await is('positioned 60.5 -60 30.5 if entity @s[distance=..1]'), short(g))
}

// A level_chunk as the game reads it: a function that says which block (its hash) is at a place.
function chunkBlocks(p) {
  const b = p.payload, sections = new Map()
  let j = 0
  const signed = () => {
    let v = 0, shift = 0, more = true
    while (more) { v |= (b[j] & 127) << shift; shift += 7; more = b[j++] > 127 }
    return (v >>> 1) ^ -(v & 1)
  }
  for (let s = 0; s < p.sub_chunk_count; s++) {
    const layers = b[j + 1], sy = b.readInt8(j + 2)
    j += 3
    for (let layer = 0; layer < layers; layer++) {
      const bits = b[j++] >> 1, from = j, per = bits && Math.floor(32 / bits)
      if (bits) j += Math.ceil(4096 / per) * 4
      const palette = Array.from({ length: bits ? signed() : 1 }, () => signed() >>> 0)
      if (layer === 0) sections.set(sy, { bits, from, per, palette })
    }
  }
  return (x, y, z) => {
    const s = sections.get(y >> 4)
    if (!s) return blockHash('minecraft:air') >>> 0
    const i = (x & 15) << 8 | (z & 15) << 4 | y & 15
    return s.palette[s.bits ? b.readUInt32LE(s.from + Math.floor(i / s.per) * 4) >>> i % s.per * s.bits & (1 << s.bits) - 1 : 0]
  }
}

// The hub plugin (API 0.88): players are sent to other servers (which this client does not go to).
async function hub(c, run, cmds) {
  const mine = require('path').join(require('path').dirname(consoleFile), 'plugins', 'hub')
  fs.mkdirSync(mine, { recursive: true })
  fs.writeFileSync(mine + '/config.toml', '[servers]\ncreative = "play.example.org:25570, bedrock.example.org:19140"\nsurvival = "survival.example.org"\n')
  const there = () => cmds().some(d => d.name === 'server')
  await run('/plugins off hub', 1000)
  for (let i = 0; i < 100 && there(); i++) await sleep(100)
  await run('/plugins on hub', 1000)
  for (let i = 0; i < 100 && !there(); i++) await sleep(100)
  await sleep(500)
  c.got.transfer = []
  let r = await run('/server creative')
  const one = c.got.transfer.map(p => [p.server_address, p.port, p.reload_world])
  check('a plugin sends a Bedrock player to the address for them', short(one) === short([['bedrock.example.org', 19140, false]]), short(one) + short(r))
  c.got.transfer = []; c.got.modal_form_request = []
  r = await run('/server')
  const form = c.got.modal_form_request[0]
  const buttons = form ? JSON.parse(form.data).buttons.map(b => b.text) : []
  if (form) c.queue('modal_form_response', { form_id: form.form_id, has_response_data: true, data: '1', has_cancel_reason: false })
  await sleep(500)
  const two = c.got.transfer.map(p => [p.server_address, p.port])
  check('or from a menu, at the port Bedrock has by itself', short(buttons) === '["creative","survival"]' && short(two) === '[["survival.example.org",19132]]', short(buttons) + short(two) + short(r))
  c.got.transfer = []
  await run('/transfer localhost')
  const three = c.got.transfer.map(p => [p.server_address, p.port])
  check('/transfer sends them too', short(three) === '[["localhost",19132]]', short(three))
}

// The quarry plugin (API 0.121): land that is put back, a compass that points there, a camera that shakes; and how
// far one sees, with the staff plugin.
async function quarry(c, run, eye, staff) {
  const [x, y, z] = [500, -60, 500]
  const said = r => r.map(t => t.replace(/§./g, ''))
  const points = () => (c.got.set_spawn_position || []).filter(p => p.spawn_type === 'world').map(p => [p.player_position.x, p.player_position.y, p.player_position.z].join(' '))
  await run('/gamemode creative'); await run(`/tp BedPlug ${x + 0.5} ${y} ${z + 0.5}`, 1000)
  const here = { x: x + 0.5, y: y + 1.62, z: z + 0.5 }
  for (let i = 0; i < 4; i++) { input(c, here); await sleep(50) }
  c.got.set_spawn_position = []
  let r = said([...await run('/quarry here 6'), ...await run('/quarry find')])
  const there = points()
  c.got.set_spawn_position = []
  r.push(...said(await run('/quarry find')))
  check('a compass points where a plugin wants it to, and then to the world\'s spawn again', short(there) === short([`${x} ${y} ${z}`]) && points().length === 1 && points()[0] !== there[0], short([r, there, points()]))
  await run(`/fill ${x - 6} ${y - 3} ${z - 6} ${x + 6} ${y - 1} ${z + 6} air`, 500)
  c.got.camera_shake = []; c.got.move_player = []
  r = said(await run('/quarry renew', 15000, 'blocks came back'))
  const shakes = (c.got.camera_shake || []).map(p => [p.action, p.intensity, p.duration].join(' '))
  check('the ground trembles', short(shakes) === short(['stop 0 0', 'add 2 5']), short(shakes))
  await sleep(300)
  const ground = await run(`/execute if block ${x + 6} ${y - 1} ${z - 6} grass_block`), edge = (c.got.move_player || []).pop()
  check('and the land is as it was', r.some(t => t.includes(`${13 * 13 * 3} blocks came back`)) && ground.some(t => t.includes('Test passed')) && edge && Math.abs(edge.position.x - (x + 8.5)) < 0.1,
    short([r, ground, edge && edge.position]))
  if (staff) {
    c.got.chunk_radius_update = []
    r = said([...await run('/view 5', 600), ...await run('/view off', 600)])
    const far = (c.got.chunk_radius_update || []).map(p => p.chunk_radius)
    check('a plugin says how far somebody sees', far[0] === 5 && far[far.length - 1] > 5, short([r, far]))
  }
  await run(`/tp BedPlug ${eye.x} ${eye.y - 1.62} ${eye.z}`, 800)
}

// The quests plugin (API 0.123): what the game counts of a player and what they carry, on a bar at the top.
async function quests(c, run, eye) {
  const [x, y, z] = [540, -60, 500]
  const titles = () => (c.got.boss_event || []).filter(b => ['show_bar', 'set_bar_title'].includes(b.type)).map(b => b.title)
  const pick = async (title) => {
    c.got.modal_form_request = []
    await run('/quests')
    const form = c.got.modal_form_request[0]
    const at = form ? JSON.parse(form.data).buttons.findIndex(b => b.text.includes(title)) : -1
    c.got.boss_event = []
    if (form) c.queue('modal_form_response', { form_id: form.form_id, has_response_data: true, data: String(at), has_cancel_reason: false })
    await sleep(400)
    return titles()
  }
  await run(`/tp BedPlug ${x + 0.5} ${y} ${z + 0.5}`, 1000)
  await run('/clear BedPlug'); await run('/gamemode survival')
  const start = await pick('The smith waits')
  c.got.boss_event = []
  await run('/give BedPlug minecraft:iron_ingot 5', 500)
  const more = titles()
  c.got.boss_event = []
  const r = await run('/give BedPlug minecraft:iron_ingot 4', 600)
  const gone = (c.got.boss_event || []).map(b => b.type)
  const left = await run('/execute if items entity BedPlug hotbar.* minecraft:iron_ingot[count=1]'), got = await run('/execute if items entity BedPlug hotbar.* minecraft:iron_pickaxe')
  check('a quest goes by what they have with them, and there is something for it', short([start, more]) === short([['The smith waits: 0/8'], ['The smith waits: 5/8']]) && gone.includes('hide_bar')
    && r.some(t => t.includes('BedPlug is through with "The smith waits"')) && [left, got].every(l => l.some(t => t.includes('Test passed'))), short([start, more, gone, r, left, got]))
  await pick('Long legs')
  c.got.boss_event = []
  const here = { x: x + 0.5, y: y + 1.62, z: z + 0.5 }
  for (let i = 0; i < 20; i++) { input(c, here); await sleep(50) }
  for (let i = 1; i <= 100; i++) {
    input(c, { x: here.x, y: here.y, z: here.z + 0.2 * i }, { delta: { x: 0, y: 0, z: 0.2 }, move_vector: { x: 0, z: 1 } })
    await sleep(50)
  }
  await sleep(1200)
  const way = titles().map(t => +(t.match(/Long legs: (\d+)\/500/) || [0, -1])[1])
  check('the way they walk is counted, and told once a second', way.length >= 3 && way.length <= 9 && way[way.length - 1] >= 17 && way[way.length - 1] <= 22, short(way))
  await pick('Something else')
  await run('/clear BedPlug'); await run('/gamemode creative')
  await run(`/tp BedPlug ${eye.x} ${eye.y - 1.62} ${eye.z}`, 800)
}

// The agenda plugin (API 0.124): what is to happen at a time of the day, and a title once a game shows the world.
async function agenda(c, run) {
  const plain = t => (t || '').replace(/§./g, '')
  // (Not at a minute that is about to begin.)
  if (Date.now() % 60000 > 45000) await sleep(60500 - Date.now() % 60000)
  const due = (Math.floor(Date.now() / 60000) + 1) * 60000
  const at = [new Date(due).getHours(), new Date(due).getMinutes()].map(n => String(n).padStart(2, '0')).join(':')
  await run(`/plugins settings agenda agenda.tasks ["The party > ${at} > say The party begins"]`)
  const r = (await run('/agenda')).map(plain)
  check('what comes next, with its day and time', r.some(t => new RegExp(`\\w{3} [\\d-]+ ${at}: The party \\(in .*\\)`).test(t)), short(r))
  const d = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedLater', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  const order = []
  d.on('error', e => console.log('ERR', e && e.message))
  d.on('packet', des => { if (des.data.name === 'set_title' && des.data.params.text) order.push(plain(des.data.params.text)) })
  // (The client says that it shows the world with this event. The showcase has a title, too.)
  const ours = () => order.filter(t => t === 'The party' || t.endsWith(`at ${at}`))
  let early = null
  d.on('play_status', p => { if (p.status === 'player_spawn') early = ours().length })
  await new Promise(ok => d.once('spawn', ok))
  await sleep(1500)
  check('who comes in reads it once their game shows the world', early === 0 && ours().length === 2, short([early, order]))
  d.disconnect()
  c.got.text = []
  const begun = () => c.got.text.filter(t => plain(t.message + (t.parameters || '')).includes('The party begins')).length
  while (!begun() && Date.now() < due + 4000) await sleep(50)
  const off = Date.now() - due
  await sleep(1500)
  check('it begins when the clock on the wall says so, once', off >= -100 && off <= 1600 && begun() === 1, short([off, begun()]))
  await run('/plugins settings agenda agenda.tasks []')
}

// The afk plugin (API 0.119): the server's menu as a page of the game's settings and as /menu.
async function away(c, run) {
  const answer = (id, data) => c.queue('modal_form_response', { form_id: id, has_response_data: true, data, has_cancel_reason: false })
  const said = () => (c.got.text || []).map(t => t.message).filter(t => t.includes('BedPlug is '))
  c.got.server_settings_response = []
  c.queue('server_settings_request', {})
  await sleep(500)
  const page = c.got.server_settings_response[0]
  const form = page ? JSON.parse(page.data) : { content: [] }
  const list = form.content.find(e => e.type === 'dropdown') || { options: [] }
  const at = list.options.indexOf('Take a break')
  check('the game\'s settings have a page of the server\'s, with what plugins put into its menu', form.type === 'custom_form' && list.options[0] === '-' && at > 0, short(form))
  const values = n => JSON.stringify(form.content.map(e => e.type === 'dropdown' ? n : null))
  c.got.text = []
  if (page) answer(page.form_id, values(0))
  await sleep(400)
  const none = said()
  if (page) answer(page.form_id, values(at))
  await sleep(500)
  check('what is picked there is done, and nothing when nothing is', short(none) === '[]' && short(said()) === '["§7BedPlug is away: taking a break"]', short(none) + short(said()))
  await run('/afk')
  check('/afk', short(said()) === '["§7BedPlug is back"]', short(said()))
  c.got.modal_form_request = []
  await run('/menu')
  const menu = c.got.modal_form_request[0]
  const buttons = menu ? JSON.parse(menu.data).buttons.map(b => b.text) : []
  const which = buttons.findIndex(b => b.startsWith('Take a break\n'))
  c.got.text = []
  if (menu) answer(menu.form_id, String(which))
  await sleep(500)
  check('/menu opens it as a form, with what each is for below its name', which >= 0 && short(said()) === '["§7BedPlug is away: taking a break"]', short(buttons) + short(said()))
  await run('/afk')
}

// The cinema plugin (API 0.89): Bedrock's own camera flies along places, by one instruction for each.
async function cinema(c, run, eye) {
  const seen = () => (c.got.camera_instruction || []).map(p => p.fade ? { dark: [p.fade.fade_in_duration, p.fade.wait_duration, p.fade.fade_out_duration, p.fade.color_rgb].map(v => typeof v === 'number' ? +v.toFixed(2) : v) }
    : p.clear ? 'clear'
      : p.instruction_set ? { at: Object.values(p.instruction_set.position).map(v => +v.toFixed(2)), look: Object.values(p.instruction_set.rotation), preset: p.instruction_set.runtime_id, ease: p.instruction_set.ease_data && [p.instruction_set.ease_data.type, p.instruction_set.ease_data.duration] } : p)
  const hud = () => (c.got.set_hud || []).map(p => [p.elements.length, p.visibility])
  const locks = () => (c.got.update_client_input_locks || []).map(p => Number(typeof p.locks === 'object' ? p.locks._value : p.locks))
  await run('/gamemode creative'); await run('/scene remove tour')
  await run('/tp BedPlug 300.5 -50 340.5 0 0', 700); let r = [...await run('/scene add tour')]
  await run('/tp BedPlug 310.5 -48 340.5 90 20', 700); r = [...r, ...await run('/scene add tour 30t 5t')]
  check('a Bedrock player makes a scene', r.some(t => t.includes('Place 1 of the scene tour')) && r.some(t => t.includes('Place 2 of')), short(r))
  c.got.camera_instruction = []; c.got.set_hud = []; c.got.update_client_input_locks = []; c.got.set_title = []
  r = await run('/scene play tour', 1500)
  const s = seen()
  check('the screen goes dark, the camera is put at the first place and the dark clears', short(s.slice(0, 3)) === short([{ dark: [0.6, 5, 0.6, { x: 0, y: 0, z: 0 }] },
    { dark: [0, 0.1, 0.6, { x: 0, y: 0, z: 0 }] }, { at: [300.5, -48.38, 340.5], look: [0, 0], preset: 3 }]), short(s) + short(r))
  check('and flies to the next in one go', short(s[3]) === short({ at: [310.5, -46.38, 340.5], look: [20, 90], preset: 3, ease: ['InOutSine', 1.5] }), short(s[3]))
  check('while the player stands still, with nothing but the scene on the screen', short(hud()) === '[[13,"hide"]]' && locks().length === 1 && locks()[0] !== 0, short([hud(), locks()]))
  await sleep(3500)
  check('and then has their own eyes back', seen().includes('clear') && short(hud()) === '[[13,"hide"],[13,"reset"]]' && locks()[1] === 0, short([seen().slice(4), hud(), locks()]))
  await run('/scene remove tour'); await run(`/tp BedPlug ${eye.x} ${(eye.y - 1.62).toFixed(2)} ${eye.z}`, 700)
}

// The masks plugin (API 0.90): who puts a mask on is a mob or somebody else to everybody but themself.
async function masks(c, run, eye) {
  const [X, Y, Z] = [340, -60, 340]
  await run('/gamemode survival'); await run('/clear'); await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} 0 0`, 900)
  const d = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedMask', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  d.got = {}
  d.on('error', e => console.log('ERR', e && e.message))
  d.on('packet', des => { const n = des.data.name; (d.got[n] = d.got[n] || []).push(des.data.params) })
  await new Promise(ok => d.once('spawn', ok))
  await sleep(900)
  const own = BigInt(d.got.start_game[0].runtime_entity_id), mine = BigInt(c.got.start_game[0].runtime_entity_id)
  await run('/effect give BedMask resistance infinite 3 true'); await run('/gamemode survival BedMask')
  c.got.add_player = []; await run(`/tp BedMask ${X + 0.5} ${Y} ${Z + 3.5} 180 0`, 900)
  const fresh = x => { for (const n of ['add_player', 'add_entity', 'remove_entity', 'move_entity', 'move_entity_delta', 'move_player', 'animate', 'entity_event', 'set_entity_data', 'mob_equipment', 'text']) x.got[n] = [] }
  const came = (x, id) => [...(x.got.add_player || []).filter(p => BigInt(p.runtime_id) === id).map(p => 'player ' + p.username), ...(x.got.add_entity || []).filter(p => BigInt(p.runtime_id) === id).map(p => p.entity_type)]
  const went = (x, id) => (x.got.remove_entity || []).filter(p => BigInt(p.entity_id_self) === id).length
  const name = m => ((m || []).find(x => x.key === 'nametag') || {}).value
  const wear = async what => { fresh(c); fresh(d); await run(`/item replace entity BedMask armor.head with ${what}`, 700) }

  await wear('masks:fox_mask')
  const fox = (c.got.add_entity || []).find(p => BigInt(p.runtime_id) === own)
  check('somebody with the fox mask on is a fox to other Bedrock players', went(c, own) === 1 && short(came(c, own)) === short(['minecraft:fox']) && !name(fox.metadata), short([went(c, own), came(c, own), fox && name(fox.metadata)]))
  check('and not to themself', !came(d, own).length && !went(d, own), short([came(d, own), went(d, own)]))
  fresh(c)
  for (let i = 1; i <= 10; i++) { input(d, { x: X + 0.5, y: Y + 1.62, z: Z + 3.5 - i * 0.1 }, { pitch: 0, yaw: 180, head_yaw: 180, delta: { x: 0, y: 0, z: -0.1 }, move_vector: { x: 0, z: 1 } }); await sleep(50) }
  await sleep(300)
  const moves = [...(c.got.move_entity || []), ...(c.got.move_entity_delta || [])].filter(p => BigInt(p.runtime_entity_id) === own)
  const last = (c.got.move_entity_delta || []).filter(p => BigInt(p.runtime_entity_id) === own && p.z !== undefined).pop() || {}
  const at = last.z !== undefined ? last.z : ((c.got.move_entity || []).filter(p => BigInt(p.runtime_entity_id) === own).pop() || { position: {} }).position.z
  check('it goes where they go', moves.length > 3 && Math.abs(at - (Z + 2.5)) < 0.15 && !(c.got.move_player || []).some(p => BigInt(p.runtime_id) === own), short([moves.length, at]))
  fresh(c); fresh(d)
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: own, action_type: 'attack', hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: { x: X + 0.5, y: Y + 1.62, z: Z + 0.5 }, click_pos: { x: 0, y: 0, z: 0 } } } })
  await sleep(500)
  const hurt = x => (x.got.entity_event || []).filter(p => BigInt(p.runtime_entity_id) === own).map(p => p.event_id)
  check('who hits the fox hits the player', hurt(c).includes('hurt_animation') && hurt(d).includes('hurt_animation'), short([hurt(c), hurt(d)]))

  skins.length = 0
  await wear('masks:stranger_mask')
  // (A person's skin follows them, once their game has been heard from again.)
  for (let i = 0; i < 6; i++) { input(c, { x: X + 0.5, y: Y + 1.62, z: Z + 0.5 }, { pitch: 0 }); await sleep(50) }
  check('another mask makes a stranger of them, in the plugin\'s skin', went(c, own) === 1 && short(came(c, own)) === short(['player ']) && skins.some(b => b.includes(Buffer.from('masks:stranger'))), short([went(c, own), came(c, own), skins.length]))
  await wear('minecraft:air')
  check('without the mask they are themself', went(c, own) === 1 && short(came(c, own)) === short(['player BedMask']), short([went(c, own), came(c, own)]))

  fresh(d)
  let r = await run('/mask as gems:ruby_beetle', 600)
  if (r.some(t => t.includes('no kind of creature'))) console.log('note  no gems here')
  else {
    const kinds = came(d, mine)
    check('/mask as: another plugin\'s mob', r.some(t => t.includes('takes you for a gems:ruby_beetle')) && short(kinds) === short(['gems:mob_ruby_beetle']), short([r, kinds]))
  }
  fresh(d); r = await run('/mask as sheep {Color:14b}', 600)
  const sheep = (d.got.add_entity || []).find(p => BigInt(p.runtime_id) === mine)
  check('or a sheep with the player\'s name over it', sheep && sheep.entity_type === 'minecraft:sheep' && name(sheep.metadata) === 'BedPlug', short([r, sheep && sheep.entity_type, sheep && name(sheep.metadata)]))
  fresh(d); await run('/mask off', 600)
  check('and /mask off ends it', short(came(d, mine)) === short(['player BedPlug']), short(came(d, mine)))
  d.close()
  await run('/gamemode creative'); await run(`/tp BedPlug ${eye.x} ${(eye.y - 1.62).toFixed(2)} ${eye.z}`, 700)
}

// The watchman plugin (API 0.95): what the button of touch screens says, and a bell that is kept silent.
async function watchman(c, run, eye, me) {
  const [X, Y, Z] = [370, -60, 370]
  await run('/clear'); await run('/time set noon'); await run('/kill @e[type=mannequin]')
  await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 3.5} 0 0`, 900)
  c.got.add_player = []; c.got.add_entity = []
  let r = await run('/watchman', 600)
  const who = [...(c.got.add_player || []), ...(c.got.add_entity || [])].filter(p => BigInt(p.runtime_id) !== me)
  check('/watchman puts somebody there', r.some(t => t.includes('Somebody keeps watch here now')) && who.length === 1, short([r, who.length]))
  await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} 0 0`, 600)
  // Pointing at somebody, as the game tells it; the button's text is data of the player's own.
  const button = async id => {
    c.got.set_entity_data = []
    c.queue('interact', { action_id: 'mouse_over_entity', target_entity_id: id, has_position: id !== 0n, position: id === 0n ? undefined : { x: 0, y: 1, z: 0 } })
    await sleep(400)
    return (c.got.set_entity_data || []).filter(p => BigInt(p.runtime_entity_id) === me).flatMap(p => p.metadata).filter(m => m.key === 'interact_text').map(m => m.value)
  }
  if (!who.length) return
  const id = BigInt(who[0].runtime_id)
  const seen = [await button(id), await button(0n)]
  check('the button of touch screens says what the plugin wrote, while one points at them', short(seen) === short([['Any news?'], ['']]), short(seen))
  await button(id)
  const at = { x: X + 0.5, y: Y + 1.62, z: Z + 0.5 }, none = { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }
  c.got.text = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: id, action_type: 'interact', hotbar_slot: 0, hand: 'main_hand', held_item: none, player_pos: at, click_pos: { x: 0, y: 0, z: 0 } } } })
  await sleep(500)
  const said = (c.got.text || []).map(t => t.message.replace(/§./g, ''))
  check('and pressing it asks them', short(said) === short(['Watchman: All is quiet']), short(said))
  await run(`/setblock ${X + 2} ${Y} ${Z + 3} bell[attachment=floor,facing=south]`)
  const ring = async () => {
    c.got.text = []; c.got.level_sound_event = []; c.got.play_sound = []; c.got.block_entity_data = []
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: X + 2, y: Y, z: Z + 3 }, face: 2, hotbar_slot: 0, hand: 'main_hand',
        held_item: none, player_pos: at, click_pos: { x: 0.5, y: 0.5, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(600)
    const heard = [...(c.got.level_sound_event || []).map(p => String(p.sound_id)), ...(c.got.play_sound || []).map(p => p.name)].filter(n => /bell/i.test(n))
    return [(c.got.text || []).map(t => t.message.replace(/§./g, '')).filter(t => t.includes('bell')).length, heard.length > 0, (c.got.block_entity_data || []).length > 0]
  }
  const first = await ring(), second = await ring()
  check('a bell calls everybody', short(first) === short([1, true, true]), short(first))
  check('and is silent when a plugin says so', short(second) === short([0, false, false]), short(second))
  await run(`/setblock ${X + 2} ${Y} ${Z + 3} air`); await run('/kill @e[type=mannequin]')
  await run(`/tp BedPlug ${eye.x} ${(eye.y - 1.62).toFixed(2)} ${eye.z}`, 700)
}

// The claims plugin (API 0.96): what a stranger on Bedrock may not do on somebody's land, and what their own game is
// told, which has done it already.
async function claims(c, run, eye) {
  const [X, Y, Z] = [420, -60, 370]
  await run('/gamemode creative'); await run('/clear'); await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} 0 0`, 900)
  await run(`/fill ${X - 6} ${Y} ${Z - 6} ${X + 6} ${Y + 2} ${Z + 6} air`); await run('/claim remove')
  const chest = { x: X + 2, y: Y, z: Z + 3 }, torch = { x: X, y: Y, z: Z + 3 }, ground = { x: X + 1, y: Y - 1, z: Z + 3 }, above = { ...ground, y: Y }
  await run(`/setblock ${chest.x} ${Y} ${chest.z} chest[facing=north]`); await run(`/setblock ${torch.x} ${Y} ${torch.z} torch`)
  let r = await run('/claim 4')
  check('/claim 4 makes the land theirs', r.some(t => t.includes('is your land now, 9 by 9')), short(r))
  const d = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedThief', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  d.got = {}
  d.on('error', e => console.log('ERR', e && e.message))
  d.on('packet', des => { const n = des.data.name; (d.got[n] = d.got[n] || []).push(des.data.params) })
  await new Promise(ok => d.once('spawn', ok))
  await sleep(900)
  await run('/gamemode survival BedThief'); await run('/clear BedThief'); await run('/effect give BedThief resistance infinite 4 true')
  await run(`/tp BedThief ${X + 1.5} ${Y} ${Z + 1.5} 0 40`, 900)
  const at = { x: X + 1.5, y: Y + 1.62, z: Z + 1.5 }, me = BigInt(d.got.start_game[0].runtime_entity_id)
  const none = { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }
  const same = (a, b) => a.x === b.x && a.y === b.y && a.z === b.z
  let held = none
  // With an item in the hand: the blocks they are told of afterwards, what is in their hand then, and the chests that open.
  const does = async (what, item) => {
    d.got.inventory_slot = []; d.got.inventory_content = []
    await run(`/item replace entity BedThief hotbar.0 with ${item || 'air'}`, 500)
    const given = [...(d.got.inventory_slot || []).filter(p => p.slot === 0).map(p => p.item), ...(d.got.inventory_content || []).filter(p => p.window_id === 'inventory').map(p => p.input[0])].pop()
    held = item ? given : none
    if (item) d.queue('mob_equipment', { runtime_entity_id: me, item: held, slot: 0, selected_slot: 0, window_id: 'inventory' })
    await sleep(200)
    for (const n of ['update_block', 'inventory_slot', 'inventory_content', 'container_open', 'text']) d.got[n] = []
    await what(); await sleep(600)
    return { blocks: p => (d.got.update_block || []).filter(u => same(u.position, p) && u.layer === 0).map(u => u.block_runtime_id >>> 0), opened: (d.got.container_open || []).length,
      hand: [...(d.got.inventory_slot || []).filter(p => p.slot === 0).map(p => p.item), ...(d.got.inventory_content || []).filter(p => p.window_id === 'inventory').map(p => p.input[0])].map(i => i.network_id) }
  }
  const click = (p, face) => d.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: p, face, hotbar_slot: 0, hand: 'main_hand', held_item: held, player_pos: at,
      click_pos: { x: 0.5, y: face === 1 ? 1 : 0.5, z: face === 1 ? 0.5 : 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  const dig = async p => { for (const action of ['start_break', 'predict_break']) { input(d, at, { pitch: 40, block_action: [{ action, position: p, face: 1 }] }); await sleep(100) } }
  const there = async (p, block) => (await run(`/execute if block ${p.x} ${p.y} ${p.z} ${block}`)).some(t => t.includes('Test passed'))
  const air = blockHash('minecraft:air')
  let a = await does(() => dig(torch))
  check('a stranger breaks nothing, and their game is given the torch back', a.blocks(torch).length && !a.blocks(torch).includes(air) && await there(torch, 'torch'), short(a.blocks(torch)))
  a = await does(() => click(chest, 2))
  check('opens no chest', !a.opened, a.opened)
  a = await does(() => click(ground, 1), 'stone')
  check('places nothing, and keeps their stone', a.blocks(above).pop() === air && await there(above, 'air') && a.hand.pop() === held.network_id, short([a.blocks(above), a.hand]))
  a = await does(() => click(ground, 1), 'water_bucket')
  const full = await run('/execute if items entity BedThief hotbar.0 water_bucket')
  check('pours nothing out, and their bucket is full again in their game', full.some(t => t.includes('Test passed')) && await there(above, 'air') && a.hand.pop() === held.network_id, short([full, a.hand, held.network_id]))
  r = await run('/claim trust BedThief')
  check('the owner trusts them', r.some(t => t.includes('BedThief may do things on this land now')), short(r))
  a = await does(() => dig(torch))
  const gone = await there(torch, 'air')
  a = await does(() => click(chest, 2))
  check('and then they may, and open the chest as well', gone && a.opened === 1, short([gone, a.opened]))
  d.close()
  r = await run('/claim remove')
  check('/claim remove gives the land up', r.some(t => t.includes("nobody's land again")), short(r))
  await run(`/fill ${X - 6} ${Y} ${Z - 6} ${X + 6} ${Y + 2} ${Z + 6} air`)
  await run(`/tp BedPlug ${eye.x} ${(eye.y - 1.62).toFixed(2)} ${eye.z}`, 700)
}

// The party plugin (plugin-sdk/examples/party): particles of a plugin's own. The pack describes them, and
// each burst says in the variables of its formulas how many fly where, in which colour. Checked in the
// Nether too: the packet names the player's dimension there, as Mojang's server does.
async function party(c, run, pack, eye) {
  const files = unzip(Buffer.concat(pack.all[0].chunks.map(p => Buffer.from(p.payload))))
  const kinds = ['paper', 'puff', 'light'].map(n => {
    const e = JSON.parse((files[`particles/party/${n}.particle.json`] || '{}').toString()).particle_effect
    return e && e.description.identifier === 'party:' + n && files[e.description.basic_render_parameters.texture + '.png'] ? Object.keys(e.components).length : 0
  })
  check('the pack has the particles of a plugin and their pictures', kinds.every(n => n >= 8), short(kinds))

  const said = p => Object.fromEntries(JSON.parse(p.molang_variables).map(v => [v.name.replace('variable.flint_', ''), v.value.value]))
  const sent = name => (c.got.spawn_particle_effect || []).filter(p => p.particle_name === 'party:' + name)
  await run('/clear'); await run('/party', 700)
  const at = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id).pop()
  c.got.spawn_particle_effect = []
  c.queue('player_hotbar', { selected_slot: at.slot, window_id: 0, select_slot: true })
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_air', trigger_type: 'player_input', block_position: { x: 0, y: 0, z: 0 }, face: 255, hotbar_slot: at.slot, hand: 'main_hand',
      held_item: at.item, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(700)
  const paper = sent('paper'), first = paper.length ? said(paper[0]) : {}
  const colours = new Set(paper.map(said).map(v => [v.r, v.g, v.b].map(x => Math.round(x * 255)).join()))
  check('a popper throws thirty scraps of paper in five colours', paper.length === 30 && colours.size === 5 && first.n === 1 && Math.hypot(first.vx, first.vy, first.vz) > 1, short([paper.length, [...colours], first]))
  const puff = sent('puff').map(said)
  check('and a puff of smoke, in one packet', puff.length === 1 && puff[0].n === 5 && Math.abs(puff[0].x - 0.1) < 1e-4 && puff[0].vx === 0, short(puff))

  c.got.spawn_particle_effect = []
  await run('/particle party:light{color:16711680,scale:2} ~ ~1 ~ 0.5 0 0.5 0.1 200 force', 500)
  let light = sent('light')
  const v = light.length ? said(light[0]) : {}
  check('the game\'s own command makes them, at most 64 at a time', light.length === 1 && v.n === 64 && v.r === 1 && v.g === 0 && v.s === 2 && light[0].dimension === 0, short([light, v]))
  await run('/execute in minecraft:the_nether run tp BedPlug 8.5 100 8.5', 2500)
  c.got.spawn_particle_effect = []
  await run('/particle party:light ~ ~1 ~', 500); await run('/particle minecraft:flame ~ ~1 ~', 500)
  light = c.got.spawn_particle_effect || []
  check('in the Nether, particles are said to be there', light.length >= 2 && light.every(p => p.dimension === 1), short(light.map(p => [p.particle_name, p.dimension])))
  await run(`/execute in minecraft:overworld run tp BedPlug ${eye.x} ${(eye.y - 1.62).toFixed(2)} ${eye.z}`, 2500)
}

// The brawl plugin (API 0.99): a player on Bedrock is knocked out instead of dying, helped up by another one, and
// thrown half as far or twice as far.
async function brawl(c, run, eye) {
  const [X, Y, Z] = [520, -60, 370]
  await run('/gamemode creative'); await run('/clear'); await run(`/fill ${X - 8} ${Y} ${Z - 8} ${X + 8} ${Y + 2} ${Z + 12} air`)
  await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} 0 0`, 900)
  const d = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedFighter', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  d.got = {}
  d.on('error', e => console.log('ERR', e && e.message))
  d.on('packet', des => { const n = des.data.name; (d.got[n] = d.got[n] || []).push(des.data.params) })
  await new Promise(ok => d.once('spawn', ok))
  await sleep(900)
  await run('/gamemode survival BedFighter'); await run('/clear BedFighter'); await run('/gamemode survival BedPlug')
  await run('/gamerule natural_health_regeneration false')
  const start = d.got.start_game[0], them = BigInt(start.runtime_entity_id)
  const attr = name => (d.got.update_attributes || []).filter(p => BigInt(p.runtime_entity_id) === them).flatMap(p => p.attributes).filter(a => a.name === name).map(a => a.current).pop()
  const health = () => attr('minecraft:health')
  const use = action => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: them, action_type: action, hotbar_slot: 0, hand: 'main_hand', held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined },
      player_pos: { x: X + 0.5, y: Y + 1.62, z: Z + 0.5 }, click_pos: { x: 0, y: 0, z: 0 } } } })
  const stand = async () => {
    await run('/effect give BedFighter instant_health 1 4', 100); await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} 0 0`, 200); await run(`/tp BedFighter ${X + 0.5} ${Y} ${Z + 2.5} 180 0`, 1200)
    d.got.set_entity_motion = []
  }
  const speeds = {}
  for (const rules of ['normal', 'combos', 'sumo']) {
    await run('/brawl ' + rules); await stand()
    use('attack'); await sleep(500)
    speeds[rules] = (d.got.set_entity_motion || []).filter(p => BigInt(p.runtime_entity_id) === them).map(p => p.velocity)
  }
  const near = (a, b) => Math.abs(a - b) < 0.002, [usual, half, double] = ['normal', 'combos', 'sumo'].map(r => speeds[r][0])
  const once = Object.values(speeds).every(s => s.length === 1)
  check('a blow throws them back, told once', once && usual.z > 0.3 && usual.y > 0.2, short(speeds))
  check('/brawl combos: half as far, /brawl sumo: twice as far', once && near(half.z, usual.z / 2) && near(double.z, usual.z * 2) && near(half.y, usual.y), short(speeds))
  await run('/brawl normal'); await stand()
  for (const n of ['death_info', 'set_title', 'respawn', 'entity_event']) d.got[n] = []
  await run('/damage BedFighter 100 generic', 600)
  const titles = (d.got.set_title || []).map(p => (p.text || '').replace(/§./g, ''))
  check('who would die is knocked out, and sees no death screen', health() === 2 && !d.got.death_info.length && !d.got.respawn.length && titles.some(t => t.includes('Knocked out')), short([health(), d.got.death_info, titles]))
  use('interact'); await sleep(700)
  check('a friend helps them up, with golden hearts', health() === 8 && attr('minecraft:absorption') === 8, short([health(), attr('minecraft:absorption')]))
  await run('/brawl final')
  await run('/damage BedFighter 100 generic', 800)
  check('in the last round whoever falls is out', d.got.death_info.length + d.got.respawn.length > 0, short([health(), d.got.death_info.length, d.got.respawn.length]))
  await run('/brawl normal'); await run('/gamerule natural_health_regeneration true')
  d.close(); await sleep(300)
  await run('/gamemode creative'); await run('/kill @e[type=item,distance=..60]')
  await run(`/tp BedPlug ${eye.x} ${(eye.y - 1.62).toFixed(2)} ${eye.z}`, 700)
}

// The garrison plugin (API 0.100): what a player on Bedrock sees of guards who fight, come along and walk a round.
// The board plugin (API 0.103): a sidebar with words that the game and the bank fill in, and lines of chat as the
// owner wants them. (Its file is empty while the other parts look at the screen and the chat.)
async function noBoard(run) {
  const mine = require('path').join(require('path').dirname(consoleFile), 'plugins', 'board')
  fs.mkdirSync(mine, { recursive: true }); fs.writeFileSync(require('path').join(mine, 'board.txt'), '# Nothing.\n')
  return run('/board reload', 500)
}
async function board(c, run, chat, me) {
  const file = require('path').join(require('path').dirname(consoleFile), 'plugins', 'board', 'board.txt')
  const lines = () => (c.got.set_score || []).flatMap(p => p.entries).filter(e => e.entry_type !== 'remove').map(e => [e.score, e.custom_name]).sort((a, b) => b[0] - a[0])
  const plain = r => r.map(t => t.replace(/§./g, ''))
  await run('/perm player BedPlug unset prefix'); await run('/perm group vip delete')
  const have = Number((/You have (\d+) coins/.exec((await run('/bank')).join(' ')) || [])[1])
  fs.writeFileSync(file, '[sidebar]\n&6&lBoard\n&7Coins: &f{bank.balance|none}\nOn {player.edition}: {player}\nTown: {town.name|no town}\n\n' +
    '[list]\n{player.prefix}{player}\n\n[name]\n{player.prefix}{player}\n\n[chat]\n{player.prefix}&f{player}&7: &f{message}\n')
  c.got.set_display_objective = []; c.got.set_score = []
  let r = await run('/board reload', 600)
  const title = (c.got.set_display_objective || []).map(p => p.display_name)
  check('an owner\'s sidebar has what the game and another plugin know in it', plain(r).includes('Read board.txt again') && have >= 0 && short(title) === short(['§6§lBoard']) &&
    short(lines()) === short([[3, `§7Coins: §f${have}`], [2, 'On Bedrock: BedPlug'], [1, 'Town: no town']]), short([r, have, title, lines()]))
  r = await run('/plugins words Hi {player}, {bank.balance|no bank}, {no.such}')
  check('/plugins words tries a text', r.includes(`Hi BedPlug, ${have}, {no.such}`), short(r))
  r = await chat('it is {bank.balance}')
  check('the chat looks as the owner says', short(r) === short(['§fBedPlug§7: §fit is {bank.balance}']), short(r))
  c.got.player_list = []; c.got.set_entity_data = []
  await run('/perm group vip set prefix "&6[VIP] "'); await run('/perm player BedPlug group add vip', 1500)
  const listed = (c.got.player_list || []).flatMap(p => p.records.records || p.records || []).map(e => e.username)
  r = await chat('and now?')
  check('with the prefix of a group before it', short(r) === short(['§6[VIP] §fBedPlug§7: §fand now?']) && listed.some(n => (n || '').startsWith('§6[VIP] ')), short([r, listed]))
  await run('/perm group vip delete')
  c.got.remove_objective = []; r = plain(await run('/board'))
  check('/board puts the sidebar away', r.some(t => t.includes('Your sidebar is away')) && short((c.got.remove_objective || []).map(p => p.objective_name)) === short(['flint.sidebar']), short([r, c.got.remove_objective]))
  await run('/board'); c.got.remove_objective = []; await noBoard(run)
  r = await chat('as ever')
  check('and without its parts all is as the game has it', short((c.got.remove_objective || []).map(p => p.objective_name)) === short(['flint.sidebar']) && r.length === 1 && !r[0].includes('§f'), short([r, c.got.remove_objective]))
}

async function garrison(c, run, eye, me) {
  const [X, Y, Z] = [620, -60, 370]
  const passed = async test => (await run('/execute ' + test, 150)).some(t => t.includes('Test passed'))
  const near = (x, far) => passed(`positioned ${x + 0.5} ${Y} ${Z + 0.5} if entity @e[type=mannequin,distance=..${far}]`)
  const none = kind => passed(`positioned ${X} ${Y} ${Z} unless entity @e[type=${kind},distance=..60]`)
  const until = async (ok, seconds) => { for (let i = 0; i < seconds * 2; i++) { if (await ok()) return true; await sleep(350) } return false }
  // (A command forgets what was said before it.)
  let heard = []
  const listen = t => heard.push((t.message || '').replace(/§./g, ''))
  c.on('text', listen)
  await run('/gamemode creative'); await run('/clear'); await run('/time set noon'); await run('/kill @e[type=mannequin]')
  await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} 0 0`, 900); await run(`/fill ${X - 4} ${Y} ${Z - 4} ${X + 16} ${Y + 2} ${Z + 6} air`)
  const hire = async what => {
    c.got.add_player = []; c.got.add_entity = []
    const r = await run('/guard ' + what, 600)
    const who = [...(c.got.add_player || []), ...(c.got.add_entity || [])].filter(p => BigInt(p.runtime_id) !== me)
    return [r, who.length ? BigInt(who[0].runtime_id) : null]
  }
  let [r, id] = await hire('sword')
  check('/guard sword puts a guard there', r.some(t => t.includes('Guard on duty')) && id !== null, short([r, id]))
  for (const n of ['animate', 'move_entity_delta', 'move_player', 'move_entity']) c.got[n] = []
  heard = []
  await run(`/summon husk ${X + 6.5} ${Y} ${Z + 0.5} {NoAI:1b}`)
  let won = await until(() => none('husk'), 12)
  const blows = (c.got.animate || []).filter(p => p.action_id === 'swing_arm' && BigInt(p.runtime_entity_id) === id).length
  const moves = ['move_entity_delta', 'move_player', 'move_entity'].flatMap(n => c.got[n] || []).filter(p => BigInt(p.runtime_entity_id ?? p.runtime_id) === id).length
  check('who calls out, walks up to a monster and kills it with blows one sees', won && blows >= 4 && moves > 10 && heard.some(t => t.includes('Guard: Halt, husk!')), short([won, blows, moves, heard]))
  check('and goes back to the post', await until(() => near(X, 1.5), 8))
  await run('/guard dismiss')
  ;[r, id] = await hire('bow'); c.got.add_entity = []
  await run(`/summon husk ${X + 10.5} ${Y} ${Z + 0.5} {NoAI:1b}`)
  won = await until(() => none('husk'), 20)
  const arrows = (c.got.add_entity || []).filter(p => p.entity_type === 'minecraft:arrow').length
  check('/guard bow: an archer does it from where they stand', won && arrows >= 3 && await near(X, 1.5), short([won, arrows]))
  await run('/guard dismiss'); await hire('sword'); r = await run('/guard follow')
  await run(`/tp BedPlug ${X + 12.5} ${Y} ${Z + 0.5} 0 0`, 300)
  check('/guard follow: they come along', r.some(t => t.includes('They are with you')) && await until(() => near(X + 12, 7), 8), short(r))
  await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} 0 0`, 300); await run('/guard mark'); await run(`/tp BedPlug ${X + 5.5} ${Y} ${Z + 0.5} 0 0`, 300); await run('/guard mark')
  r = await run('/guard round'); heard = []
  const out = await until(() => near(X + 5, 1.2), 20), back = await until(() => near(X, 1.2), 12)
  check('/guard round: from one place to the other and back', r.some(t => t.includes('They are on their round')) && out && back && await until(() => heard.some(t => t.includes('Guard: All is quiet')), 8), short([r, out, back, heard]))
  c.removeListener('text', listen)
  await run('/guard dismiss'); await run('/kill @e[type=mannequin]')
  await run(`/tp BedPlug ${eye.x} ${(eye.y - 1.62).toFixed(2)} ${eye.z}`, 700)
}

// The kennel plugin (API 0.98): a pet that a stranger on Bedrock neither leads nor hurts, until it is given to them.
async function kennel(c, run, eye) {
  const [X, Y, Z] = [470, -60, 370]
  const passed = async test => (await run('/execute ' + test)).some(t => t.includes('Test passed'))
  await run('/gamemode creative'); await run('/clear'); await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z - 0.5} 0 20`, 900)
  const d = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedThief', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  d.got = {}
  d.on('error', e => console.log('ERR', e && e.message))
  d.on('packet', des => { const n = des.data.name; (d.got[n] = d.got[n] || []).push(des.data.params) })
  await new Promise(ok => d.once('spawn', ok))
  await sleep(900)
  await run('/gamemode survival BedThief'); await run('/clear BedThief'); await run(`/tp BedThief ${X + 2.5} ${Y} ${Z + 2.5} 90 15`, 900)
  const me = BigInt(d.got.start_game[0].runtime_entity_id), at = { x: X + 2.5, y: Y + 1.62, z: Z + 2.5 }
  d.got.add_entity = []
  await run(`/summon wolf ${X + 0.5} ${Y} ${Z + 2.5} {NoAI:1b}`, 700)
  await run('/data modify entity @e[type=wolf,limit=1,sort=nearest] Owner set from entity BedPlug UUID')
  const wolf = (d.got.add_entity || []).filter(p => p.entity_type === 'minecraft:wolf').map(p => BigInt(p.runtime_id)).pop()
  let r = await run('/pets')
  check("/pets tells whose the wolf is", wolf !== undefined && r.some(t => t.includes("This wolf is BedPlug's")), short(r))
  const none = { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }
  const use = async (action, item) => {
    d.got.inventory_slot = []; d.got.inventory_content = []
    await run(`/item replace entity BedThief hotbar.0 with ${item || 'air'}`, 500)
    const given = [...(d.got.inventory_slot || []).filter(p => p.slot === 0).map(p => p.item), ...(d.got.inventory_content || []).filter(p => p.window_id === 'inventory').map(p => p.input[0])].pop()
    const held = item ? given : none
    if (item) d.queue('mob_equipment', { runtime_entity_id: me, item: held, slot: 0, selected_slot: 0, window_id: 'inventory' })
    await sleep(200)
    for (const n of ['set_title', 'text', 'entity_event']) d.got[n] = []
    d.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
      transaction_data: { entity_runtime_id: wolf, action_type: action, hotbar_slot: 0, hand: 'main_hand', held_item: held, player_pos: at, click_pos: { x: 0, y: 0, z: 0 } } } })
    await sleep(500)
    const hurt = (d.got.entity_event || []).filter(p => BigInt(p.runtime_entity_id) === wolf && /hurt/.test(String(p.event_id))).length
    return { hurt, said: [...(d.got.set_title || []).map(p => p.text), ...(d.got.text || []).map(p => p.message || '')].map(t => t.replace(/§./g, '')).filter(t => t.includes('This is')) }
  }
  const led = () => passed(`positioned ${X} ${Y} ${Z} as @e[type=wolf,distance=..9] on leasher if entity @s[name=BedThief]`)
  let a = await use('interact', 'lead')
  const kept = await passed('if items entity BedThief hotbar.0 lead')
  check('a stranger puts no lead on it, and keeps it', short(a.said) === short(["This is BedPlug's"]) && !await led() && kept, short([a, kept]))
  a = await use('attack')
  check('nor do they hurt it', short(a.said) === short(["This is BedPlug's"]) && !a.hurt, short(a))
  r = await run('/pets give BedThief')
  check('/pets give gives it away', r.some(t => t.includes("This wolf is BedThief's now")), short(r))
  a = await use('interact', 'lead')
  check('and then they lead it', !a.said.length && await led(), short(a))
  d.close(); await sleep(300)
  await run('/kill @e[type=wolf,distance=..60]'); await run('/kill @e[type=item,distance=..60]')
  await run(`/tp BedPlug ${eye.x} ${(eye.y - 1.62).toFixed(2)} ${eye.z}`, 700)
}

// The wardrobe plugin (API 0.91): a player in another skin, for everybody and themself.
async function wardrobe(c, run) {
  await run('/gamemode creative')
  const d = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedSkin', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  d.got = {}
  d.on('error', e => console.log('ERR', e && e.message))
  d.on('packet', des => { const n = des.data.name; (d.got[n] = d.got[n] || []).push(des.data.params) })
  await new Promise(ok => d.once('spawn', ok))
  await sleep(900)
  const fresh = () => { for (const x of [c, d]) for (const n of ['player_list', 'add_player', 'remove_entity', 'text', 'modal_form_request']) x.got[n] = [] }
  const ids = x => (x.got.player_list || []).flatMap(p => (p.records || [])).filter(r => r.username === 'BedPlug' && r.skin_data).map(r => r.skin_data.skin_id)
  const own = (d.got.player_list || []).flatMap(p => (p.records || [])).filter(r => r.username === 'BedPlug' && r.skin_data).map(r => r.skin_data.skin_id).pop()
  const choose = async button => {
    fresh(); await run('/skin', 600)
    const f = (c.got.modal_form_request || []).pop(); if (!f) return {}
    c.got.text = []
    c.queue('modal_form_response', { form_id: f.form_id, has_response_data: true, data: button + '\n', has_cancel_reason: false })
    await sleep(600)
    return JSON.parse(f.data)
  }
  const told = () => (c.got.text || []).map(t => t.message)

  const form = await choose(1)
  check('/skin opens the wardrobe', short((form.buttons || []).map(b => b.text)) === short(['Diver', 'Knight', 'Gardener', 'My own skin']), short(form))
  const seen = [ids(d), ids(c)]
  check('the skin that was chosen is on the player, for others and themself', seen.every(s => s.length === 1 && s[0].includes('wardrobe:knight')), short(seen))
  check('nobody goes and comes back for that, and the plugin hears of it', !(d.got.remove_entity || []).length && !(d.got.add_player || []).length && short(told()) === short(['You wear the Knight skin now']), short([(d.got.remove_entity || []).length, told()]))
  fresh(); let r = await run('/skin of BedSkin', 700)
  const lent = ids(d)
  check('somebody who is here lends theirs', lent.length === 1 && !lent[0].includes('wardrobe') && r.some(t => t.includes("You wear BedSkin's skin now")), short([lent, r]))
  fresh(); r = await run('/skin of Nobody99', 4000)
  check('a skin that cannot be had is said to be so', r.some(t => t.includes('Mojang knows no player Nobody99')) && !ids(d).length, short([r, ids(d)]))
  await choose(0); fresh(); r = await run('/skin off', 600)
  check('/skin off brings back their own', short(ids(d)) === short([own]) && short(ids(c)) === short([own]) && r.some(t => t.includes('You wear your own skin')), short([own, ids(d), ids(c), r]))
  d.close(); await sleep(300)
}

// The gallery plugin (API 0.92): a disc, a goat horn's call and paintings of its own. Bedrock's game knows none of the
// three: it is played the sounds by their names in the pack, and the picture lies over a painting of the game's own.
async function gallery(c, run, eye) {
  const [X, Y, Z] = [300, -60, 460], at = { x: X + 0.5, y: Y + 1.62, z: Z + 0.5 }
  const list = (((((c.got.available_entity_identifiers || [])[0] || {}).nbt || {}).value || {}).idlist || {}).value || {}
  const kinds = (list.value || []).map(e => e.id.value).filter(id => id.startsWith('gallery:'))
  check('the pictures are kinds of actors the game is told of', short(kinds) === short(['gallery:painting_dawn', 'gallery:painting_spark']), short(kinds))
  await run('/gamemode survival'); await run('/clear'); await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} 0 0`, 700)
  await run(`/fill ${X - 4} ${Y} ${Z - 4} ${X + 6} ${Y + 4} ${Z + 6} minecraft:air`); await run('/kill @e[type=!player]')
  const fresh = () => { for (const n of ['play_sound', 'clientbound_update_sound_data', 'level_sound_event', 'text', 'add_painting', 'add_entity', 'remove_entity', 'add_item_entity', 'player_start_item_cooldown']) c.got[n] = [] }
  const take = async piece => {
    await run('/clear'); c.got.inventory_slot = []; await run('/gallery ' + piece, 500)
    const s = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id).pop()
    if (s) c.queue('mob_equipment', { runtime_entity_id: c.got.start_game[0].runtime_entity_id, item: s.item, slot: s.slot, selected_slot: s.slot, window_id: 'inventory' })
    await sleep(200)
    return s || { slot: 0, item: { network_id: 0 } }
  }
  const lore = s => ((((((s.item.extra || {}).nbt || {}).nbt || {}).value || {}).display || {}).value || {}).Lore
  const says = s => { const l = lore(s); return l ? l.value.value.map(t => t.replace(/§./g, '')) : [] }
  const use = async (s, pos, face, type) => {
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: type || 'click_block', trigger_type: 'player_input', block_position: pos, face, hotbar_slot: s.slot, hand: 'main_hand',
        held_item: s.item, player_pos: at, click_pos: { x: 0.5, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(500)
  }
  const played = () => (c.got.play_sound || []).filter(p => p.name.startsWith('gallery')).map(p => [p.name, p.volume, ...['x', 'y', 'z'].map(a => p.coordinates[a] / 8)])
  const stopped = () => (c.got.clientbound_update_sound_data || []).length

  const juke = { x: X + 2, y: Y, z: Z }
  await run(`/setblock ${juke.x} ${Y} ${Z} minecraft:jukebox`)
  const disc = await take('disc'); fresh(); await use(disc, juke, 1)
  check('the disc says what is on it', short(says(disc)) === short(['Flint - Waltz for Sparks']), short(says(disc)))
  check('the jukebox plays it to Bedrock players from where it stands, heard 64 blocks away', short(played()) === short([['gallery.waltz.far', 4, X + 2.5, Y + 0.5, Z + 0.5]]), short(c.got.play_sound))
  check('and no record of the game', !(c.got.play_sound || []).some(p => p.name.startsWith('record.')), short(c.got.play_sound))
  const popup = (c.got.text || []).filter(p => p.type === 'jukebox_popup').map(p => p.parameters)
  check('they read its name', short(popup) === short([['Flint - Waltz for Sparks']]), short(popup))
  fresh(); await run('/clear'); await use({ slot: 0, item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined } }, juke, 1)
  check('a click stops it', stopped() === 1, short(stopped()))
  await run(`/setblock ${juke.x} ${Y} ${Z} minecraft:air`); await run('/kill @e[type=item]')

  const horn = await take('horn'); fresh(); await use(horn, { x: 0, y: 0, z: 0 }, 255, 'click_air')
  check('the horn says what it plays', short(says(horn)) === short(['Muster']), short(says(horn)))
  const call = played()
  check('and its call is heard, as far as the plugin says', call.length === 1 && call[0][0] === 'gallery.muster.far' && call[0][1] === 8 && !(c.got.level_sound_event || []).some(p => String(p.sound_id).startsWith('horn')), short(c.got.play_sound))
  await sleep(300)

  await run(`/fill ${X - 3} ${Y} ${Z + 3} ${X + 3} ${Y + 3} ${Z + 3} minecraft:stone`)
  const dawn = await take('dawn'); fresh(); await use(dawn, { x: X, y: Y + 1, z: Z + 3 }, 2)
  check('a painting says what it shows', short(says(dawn)) === short(['Dawn over the Hills', 'Flint', '4x2']), short(says(dawn)))
  const hung = (c.got.add_painting || [])[0], over = (c.got.add_entity || []).find(p => p.entity_type === 'gallery:painting_dawn')
  const where = p => p && ['x', 'y', 'z'].map(a => +(p.coordinates || p.position)[a].toFixed(3))
  check('it hangs as one of the game\'s own of that size, with the picture over it', hung && over && short(where(hung)) === short([X, Y + 2, Z + 2.969]) && short(where(over)) === short([X, Y + 1, Z + 2.969]) && over.yaw === 180, short([hung, over]))
  const box = over ? over.metadata.filter(m => ['boundingbox_width', 'boundingbox_height'].includes(m.key)).map(m => m.value) : []
  check('the picture has no box, so clicks go to the painting', short(box) === short([0, 0]), short(box))
  if (hung) {
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
      transaction_data: { entity_runtime_id: BigInt(hung.runtime_entity_id), action_type: 'attack', hotbar_slot: 8, hand: 'main_hand',
        held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: at, click_pos: { x: 0, y: 0, z: 0 } } } })
    await sleep(600)
    const gone = (c.got.remove_entity || []).map(p => BigInt(p.entity_id_self))
    check('a blow takes both off the wall', gone.includes(BigInt(hung.entity_id_self)) && gone.includes(BigInt(over.unique_id)), short([gone, hung.entity_id_self, over.unique_id]))
  }
  await run(`/fill ${X - 4} ${Y} ${Z - 4} ${X + 6} ${Y + 4} ${Z + 6} minecraft:air`); await run('/kill @e[type=item]'); await run('/clear')
}

// The sheriff plugin (API 0.93): warnings that end in a ban, and the list of bans as a menu whose buttons lift them.
async function sheriff(c, run) {
  const plain = v => short(v).replace(/§./g, '')
  const lines = () => (c.got.text || []).map(t => t.message || '').join('\n').replace(/§./g, '')
  const comes = async () => {
    const g = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedGuest', raknetBackend: 'jsp-raknet', version: '1.26.70' })
    const guest = { g, why: null, here: false }
    g.on('packet', des => { if (des.data.name === 'disconnect') guest.why = des.data.params; if (des.data.name === 'start_game') guest.here = true })
    g.on('kick', p => { guest.why = guest.why || p })
    g.on('error', () => {})
    for (let i = 0; i < 60 && !guest.why && !guest.here; i++) await sleep(100)
    await sleep(500)
    return guest
  }
  fs.appendFileSync(consoleFile, 'pardon BedGuest\nwhitelist off\n'); await sleep(300)
  let guest = await comes()
  check('the guest is in', guest.here && !guest.why, plain(guest.why))
  await run('/warn BedGuest too loud'); await run('/warn bedguest still loud')
  check('two warnings are none too many', !guest.why, plain(guest.why))
  c.got.text = []; await run('/warn BedGuest far too loud', 900)
  check('the third sends a Bedrock player away with the reason', plain(guest.why).includes('Too many warnings: too loud, still loud, far too loud'), plain(guest.why))
  check('the staff hears of it', lines().includes('[Sheriff] BedPlug banned BedGuest 1 d'), lines())
  try { guest.g.close() } catch (e) {}
  guest = await comes()
  check('and who comes back reads it again', !guest.here && plain(guest.why).includes('Too many warnings'), plain(guest.why))
  try { guest.g.close() } catch (e) {}

  c.got.modal_form_request = []; await run('/sheriff bans', 700)
  const f = (c.got.modal_form_request || []).pop()
  const buttons = f ? JSON.parse(f.data).buttons.map(b => b.text) : []
  check('the bans are in a menu', buttons.some(b => b.includes('BedGuest (1 d): Too many warnings')), short(buttons))
  c.got.text = []
  if (f) c.queue('modal_form_response', { form_id: f.form_id, has_response_data: true, data: String(buttons.findIndex(b => b.includes('BedGuest'))), has_cancel_reason: false })
  await sleep(700)
  check('a press on the name lifts the ban', lines().includes('The ban is lifted') && lines().includes('BedGuest may come in again'), lines())
  guest = await comes()
  check('and they are back in', guest.here && !guest.why, plain(guest.why))
  try { guest.g.close() } catch (e) {}
  await sleep(300)
}

// The votes plugin: a vote (a pretended one here, /votes test) rewards a Bedrock player too.
async function votes(c, run) {
  await run('/gamemode creative'); await run('/clear'); c.got.text = []
  await run('/votes test BedPlug', 800)
  const told = (c.got.text || []).map(t => t.message), has = await run('/execute if items entity @s container.* minecraft:diamond')
  check('a vote is told and rewarded on Bedrock too', told.some(t => t.includes('BedPlug') && t.includes('voted')) && has.some(t => t.includes('Test passed')), short([...told, ...has]))
  await run('/clear')
}

// Freight wagons (API 0.84): an arrow in a moving structure goes along, and players see both go.
async function wagon(c, run) {
  const [X, Y, Z] = [340, -60, 340]
  const is = async test => (await run('/execute ' + test, 250)).some(t => t.includes('Test passed'))
  await run('/gamemode creative'); await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} -90 0`, 1500)
  await run(`/fill ${X - 4} ${Y} ${Z - 8} ${X + 20} ${Y + 6} ${Z + 8} air`)
  await run(`/setblock ${X + 3} ${Y + 1} ${Z} hopper[facing=down]{Items:[{Slot:0b,id:"minecraft:apple",count:3}]}`)
  c.got.add_entity = []; c.got.move_entity = []; c.got.move_entity_delta = []; c.got.text = []
  await run('/wagon 8', 2500)
  const blocks = (c.got.add_entity || []).filter(p => p.entity_type === 'minecraft:falling_block').map(p => String(p.runtime_id))
  check('a Bedrock player gets a wagon, and a hopper loads it', blocks.length >= 9 && await is(`unless items block ${X + 3} ${Y + 1} ${Z} container.* *`), short([blocks.length, (c.got.text || []).map(t => t.message)]))
  // (It leaves five seconds after it came. The arrow comes from the side, below its target.)
  await run(`/summon arrow ${X + 4.5} ${Y + 0.5} ${Z + 5} {Motion:[0.0,0.0,-2.5],NoGravity:1b,pickup:1b}`, 600)
  const arrow = (c.got.add_entity || []).find(p => p.entity_type === 'minecraft:arrow')
  const id = arrow && String(arrow.runtime_id)
  const near = async x => is(`if entity @e[type=arrow,x=${x},y=${Y + 0.5},z=${Z + 2.05},distance=..0.1]`)
  const before = await near(X + 4.5)
  await sleep(4500)
  const after = await near(X + 12.5)
  const last = (c.got.move_entity || []).filter(p => String(p.runtime_entity_id) === id).pop()
  const way = (c.got.move_entity_delta || []).filter(p => String(p.runtime_entity_id) === id).pop()
  const at = last ? last.position : way
  check('an arrow sticks in it and goes along', before && after, short([before, after]))
  // (A move names only what is new of it, and the arrow goes along x alone.)
  check('and a Bedrock player sees it there', at && Math.abs(at.x - (X + 12.5)) < 0.1 && (at.z === undefined || Math.abs(at.z - (Z + 2.05)) < 0.1), short([id, last, way]))
  await run(`/tp BedPlug ${X + 12.5} ${Y + 1} ${Z + 0.5} -90 0`, 400)
  const gone = await run('/wagon gone', 500)
  check('and /wagon gone takes it away', gone.some(t => t.includes('It is gone')), short(gone))
  await run('/kill @e[type=arrow]'); await run('/kill @e[type=item]'); await run('/clear')
  await run(`/fill ${X - 4} ${Y} ${Z - 8} ${X + 20} ${Y + 6} ${Z + 8} air`); await run('/tp BedPlug 0 -60 0', 800)
}

// Many blocks changed at once (API 0.82), with the small world editor.
// The lines and words that plugins draw (API 0.122), in gophertunnel's layout of PrimitiveShapes:
// { id, line: [from, to], colour }, { id, text, at } or, for one that goes, { id }.
function drawn(b) {
  let i = 2
  const uv = () => { let v = 0n, s = 0n, x; do { x = b[i++]; v |= BigInt(x & 0x7f) << s; s += 7n } while (x & 0x80); return v }
  const f32 = () => { i += 4; return b.readFloatLE(i - 4) }
  const vec = () => [f32(), f32(), f32()]
  const opt = f => b[i++] !== 0 ? f() : undefined
  const colour = () => { i += 4; return b.readUInt32LE(i - 4).toString(16) }
  const out = []
  for (let n = Number(uv()); n > 0; n--) {
    const s = { id: uv(), type: opt(() => b[i++]), at: opt(vec), scale: opt(f32), turn: opt(vec), left: opt(f32), far: opt(f32), colour: opt(colour), dim: opt(uv), on: opt(uv) }
    const data = Number(uv())
    if (data === 4) s.line = [s.at, vec()]
    if (data === 2) {
      const n = Number(uv())
      s.text = b.slice(i, i + n).toString(); i += n
      s.turns = b[i++] === 0; s.behind = opt(colour); s.gap = f32(); s.hidden = b[i++] !== 0; i += 2
    }
    out.push(s)
  }
  if (i !== b.length) check('shapes are read to their end', false, `${i} of ${b.length}`)
  return out
}

/// The lines the client still has.
const lines = c => [...new Map((c.got.drawn || []).map(s => [s.id, s])).values()].filter(s => s.line)

async function mason(c, run, rid) {
  const [X, Y, Z] = [300, -60, 300], here = { x: X + 1.5, y: Y + 1.62, z: Z - 1.5 }
  const is = async test => (await run('/execute ' + test)).some(t => t.includes('Test passed'))
  const tips = () => (c.got.text || []).map(t => t.message)
  await run('/gamemode creative'); await run('/clear'); await run(`/tp BedPlug ${here.x} ${Y} ${here.z}`, 1500)
  await run(`/setblock ${X} ${Y} ${Z} minecraft:oak_planks`); await run(`/setblock ${X + 1} ${Y} ${Z + 1} minecraft:chest{Items:[{Slot:3b,id:"minecraft:apple",count:5}]}`)
  await run(`/setblock ${X + 2} ${Y + 1} ${Z + 1} minecraft:stone`)
  c.got.inventory_slot = []
  await run('/mason wand', 500)
  const axe = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id !== 0).pop()
  if (axe) c.queue('mob_equipment', { runtime_entity_id: rid, item: axe.item, slot: axe.slot, selected_slot: axe.slot, window_id: 'inventory' })
  await sleep(200)
  c.got.text = []; c.got.drawn = []
  input(c, here, { block_action: [{ action: 'start_break', position: { x: X, y: Y, z: Z }, face: 1 }] })
  await sleep(400)
  if (axe) c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: X + 2, y: Y + 1, z: Z + 1 }, face: 2, hotbar_slot: axe.slot, hand: 'main_hand',
      held_item: axe.item, player_pos: here, click_pos: { x: 0.5, y: 0.5, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(400)
  const told = tips()
  check('a Bedrock player marks a box with the axe', axe && told.some(t => t.includes(`Corner 1: ${X} ${Y} ${Z}`)) && told.some(t => t.includes(`Corner 2: ${X + 2} ${Y + 1} ${Z + 1}`) && t.includes('(12 blocks)')) &&
    await is(`if block ${X} ${Y} ${Z} oak_planks`) && await is(`if block ${X + 2} ${Y + 1} ${Z} air`), short(told))
  // The box and its two corners, in lines.
  const edges = (lo, hi) => {
    const corner = n => [0, 1, 2].map(i => n >> i & 1 ? hi[i] + 1 : lo[i])
    return [...Array(8).keys()].flatMap(n => [0, 1, 2].filter(i => !(n >> i & 1)).map(i => [corner(n), corner(n | 1 << i)]))
  }
  const [low, high] = [[X, Y, Z], [X + 2, Y + 1, Z + 1]], texts = l => l.map(e => JSON.stringify(e)).sort().join()
  const have = lines(c), gold = have.filter(s => s.colour === 'ffffaa00')
  check('a Bedrock player sees the edges of the box', texts(have.map(s => s.line)) === texts([...edges(low, low), ...edges(high, high), ...edges(low, high)]) &&
    texts(gold.map(s => s.line)) === texts(edges(low, high)) && have.every(s => s.type === 0 && s.dim === 0n && s.on === undefined), short(have.map(s => [s.line, s.colour])))
  await run('/mason none', 400)
  check('/mason none takes the lines away', lines(c).length === 0, short(lines(c)))
  // 32 by 20 by 32, over parts of nine chunks.
  const [lo, hi] = [[X - 4, Y, Z - 4], [X + 27, Y + 19, Z + 27]]
  for (const [i, p] of [lo, hi].entries()) { await run(`/tp BedPlug ${p[0]}.5 ${p[1]} ${p[2]}.5`, 300); await run(`/mason ${i + 1}`) }
  await run(`/tp BedPlug ${X - 6}.5 ${Y} ${Z - 6}.5`, 1000)
  const change = async cmd => {
    c.got.level_chunk = []
    const said = await run(cmd, 1500)
    const have = new Map((c.got.level_chunk || []).filter(k => k.sub_chunk_count > 0).map(k => [k.x + ' ' + k.z, chunkBlocks(k)]))
    const sums = {}
    for (let x = lo[0]; x <= hi[0]; x++) for (let z = lo[2]; z <= hi[2]; z++) {
      const at = have.get((x >> 4) + ' ' + (z >> 4))
      for (let y = lo[1]; y <= hi[1]; y++) { const b = at ? at(x, y, z) : 'none'; sums[b] = (sums[b] || 0) + 1 }
    }
    return [said.map(t => t.replace(/§./g, '')).find(t => t.includes('changed')), sums]
  }
  const [stone, air] = ['stone', 'air'].map(b => blockHash('minecraft:' + b) >>> 0)
  let r = await change('/mason set stone')
  check('20,480 blocks are stone at once, and the chunks come again with them', r[0] === '20,479 blocks changed' && r[1][stone] === 20480, short(r))
  r = await change('/mason undo')
  check('and all is as it was again, with what the chest holds', r[0] === '20,479 blocks changed' && r[1][air] === 20477 && r[1][stone] === 1 && await is(`if block ${X + 1} ${Y} ${Z + 1} chest{Items:[{Slot:3b,id:"minecraft:apple",count:5}]}`), short(r))
  await run('/mason set air', 800); await run('/clear')

  // Into a file of Bedrock's structure blocks and out of it again (API 0.94). What this edition keeps
  // beside a block (the colour of a bed, the way a head looks) is told with it.
  const actor = (x, y, z) => ((c.got.block_entity_data || []).filter(p => p.position.x === x && p.position.y === y && p.position.z === z).pop() || { nbt: { value: {} } }).nbt.value
  const val = (a, k) => (a[k] || {}).value
  c.got.block_entity_data = []
  for (const b of [`${X} ${Y} ${Z} lime_bed[facing=south,part=foot]`, `${X} ${Y} ${Z + 1} lime_bed[facing=south,part=head]`, `${X + 1} ${Y} ${Z} player_head[rotation=5]`,
    `${X + 1} ${Y} ${Z + 1} chest{Items:[{Slot:3b,id:"minecraft:apple",count:5}]}`]) await run('/setblock ' + b)
  const told2 = [actor(X, Y, Z), actor(X, Y, Z + 1), actor(X + 1, Y, Z)]
  check('a Bedrock player is told the colour of a bed and which way a head looks', told2.slice(0, 2).every(a => val(a, 'id') === 'Bed' && val(a, 'color') === 5) && val(told2[2], 'id') === 'Skull' && val(told2[2], 'Rotation') === 112.5, short(told2))
  for (const [i, p] of [[X, Z], [X + 1, Z + 1]].entries()) { await run(`/tp BedPlug ${p[0]}.5 ${Y} ${p[1]}.5`, 300); await run(`/mason ${i + 1}`) }
  const plain = async (cmd, ms) => (await run(cmd, ms)).map(t => t.replace(/§./g, '')).join(' ')
  const said = [await plain('/mason copy'), await plain('/mason save bed.mcstructure', 600), await plain('/mason load bed.mcstructure', 600)]
  await run(`/tp BedPlug ${X + 7}.5 ${Y} ${Z - 1}.5`, 500)
  c.got.block_entity_data = []
  said.push(await plain('/mason paste', 800))
  const again = [actor(X + 8, Y, Z), actor(X + 8, Y, Z + 1), actor(X + 9, Y, Z)]
  check('blocks go into a file of Bedrock\'s structure blocks and come out the same', said[0].includes('4 blocks copied') && said[1].includes('bed.mcstructure: ') && said[2].includes('2 x 1 x 2 with 0 living in it') && said[3].includes('4 blocks changed') &&
    await is(`if blocks ${X} ${Y} ${Z} ${X + 1} ${Y} ${Z + 1} ${X + 8} ${Y} ${Z} all`) && val(again[0], 'color') === 5 && val(again[1], 'color') === 5 && val(again[2], 'Rotation') === 112.5, short([said, again]))
  await run('/mason undo', 500); await run(`/fill ${X} ${Y} ${Z} ${X + 9} ${Y} ${Z + 1} air`); await run('/kill @e[type=item]')

  // A brush works where one looks, with a click in the air.
  await run('/clear'); await run(`/tp BedPlug ${X}.5 ${Y} ${Z}.5 0 30`, 500)
  c.got.inventory_slot = []
  await run('/mason brush ball 1 stone', 500)
  const brush = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id !== 0).pop()
  if (brush) c.queue('mob_equipment', { runtime_entity_id: rid, item: brush.item, slot: brush.slot, selected_slot: brush.slot, window_id: 'inventory' })
  await sleep(200); c.got.text = []
  if (brush) c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_air', trigger_type: 'player_input', block_position: { x: 0, y: 0, z: 0 }, face: 255, hotbar_slot: brush.slot, hand: 'main_hand',
      held_item: brush.item, player_pos: { x: X + 0.5, y: Y + 1.62, z: Z + 0.5 }, click_pos: { x: 0, y: 0, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(400)
  check('a brush builds a ball where its player looks', tips().some(t => t.includes('19 blocks changed')) && await is(`if block ${X} ${Y} ${Z + 3} stone`), short(tips()))
  await run('/mason undo', 400); await run('/clear')
  check('and it is gone again', await is(`if block ${X} ${Y} ${Z + 3} air`), short(tips()))
}

// Commands whose plugin says how they are written (API 0.87): what the client is told of them,
// and what the plugin hears.
async function warps(c, run, cmds) {
  const plain = async (cmd, ms) => (await run(cmd, ms)).map(t => t.replace(/§./g, ''))
  const list = () => (c.got.available_commands || []).slice(-1)[0]
  const forms = n => ((cmds().find(d => d.name === n) || {}).overloads || []).map(o => o.parameters.map(p => p.parameter_name).join(' '))
  await run('/tp BedPlug 700.5 -60 700.5', 800)
  for (const n of ['home', 'dock']) await run('/delwarp ' + n, 150)
  const who = ((cmds().find(d => d.name === 'warp') || {}).overloads || [])[0]
  check('a command is listed with each way to write it', forms('warp')[0] === 'name who' && who.parameters.map(p => p.optional).join() === 'false,true' && forms('parts').includes('position value') && forms('parts').length > 5, short(forms('warp')) + ' ' + short(forms('parts')))
  c.got.update_soft_enum = []
  let r = await plain('/setwarp home', 2600)
  const told = (c.got.update_soft_enum || []).slice(-1)[0]
  check('a Bedrock player gives a place a name, and is told that there is one more', r.some(t => t === 'home is at 700.5 -60.0 700.5 now') && told && told.options.includes('home') && list().dynamic_enums.some(e => e.name === told.enum_type), short(r) + ' ' + short(told))
  await run('/setwarp dock 720 -60 720')
  c.got.move_player = []
  r = await plain('/warp dock')
  check('goes there', r.some(t => t === 'BedPlug is at dock now') && await (async () => (await run('/execute if entity @s[x=720,y=-60,z=720,dx=0,dy=1,dz=0]')).some(t => t.includes('Test passed')))(), short(r))
  r = [...await plain('/parts whole 12'), ...await plain('/parts item diamond_sword'), ...await plain('/parts players @a[name=BedPlug]'), ...await plain('/parts text "a b" c d'), ...await plain('/parts whole 99')]
  check('and what they type is worked out', ['whole: 12', 'item: minecraft:diamond_sword, damaged by 0', 'players: players: BedPlug', 'text: the text "a b" and the text "c d"'].every(w => r.includes(w)) && r.some(t => t.includes('must not be more than 64')), short(r))
  r = await plain('/warp nowhere')
  check('or refused by the plugin', r.includes('There is no warp called nowhere: /warps lists them'), short(r))
  const names = list().dynamic_enums.find(e => e.name === 'plugin_id')
  check('/plugins and /perm are listed word by word for who runs the server', names && names.values.includes('warps') && forms('plugins').some(f => f.endsWith('plugin')) &&
    forms('perm').some(f => f.endsWith('permission')) && forms('perm').some(f => f.endsWith('group')) && forms('perm').some(f => f.endsWith('group for time')), short(names) + ' ' + short(forms('plugins')) + ' ' + short(forms('perm')))
  r = [...await plain('/plugins warps'), ...await plain('/perm check BedPlug warps.edit')]
  check('and do what they did', r.some(t => t.startsWith('warps 0.1.0')) && r.includes('BedPlug has warps.edit'), short(r))
}

// The parlour plugin (API 0.105): furniture over several blocks. Bedrock is told of a block with a property that says
// which place each is, and the pack has the part of the model that is in it. A player puts a sofa down, sits on the
// half they clicked and gets up again, and digs it at its other place.
async function parlour(c, run, pack, eye, start) {
  const plain = v => v && v.value !== undefined && v.type !== undefined ? plain(v.value) : Array.isArray(v) ? v.map(plain) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, plain(x)])) : v
  const rid = BigInt(start.runtime_entity_id), [X, Y, Z] = [460, -60, 370]
  const at = { x: X + 0.5, y: Y + 1.62, z: Z + 0.5 }, first = { x: X, y: Y, z: Z + 3 }, second = { ...first, x: X + 1 }
  await run('/gamemode creative'); await run('/clear'); await run('/gamerule spawn_mobs false'); await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} 0 30`, 1000)
  const clean = async () => { await run(`/fill ${X - 6} ${Y} ${Z - 6} ${X + 6} ${Y + 3} ${Z + 6} air`); await run('/kill @e[type=item]') }
  await clean()

  // Its definition: each place has the geometry of what is in it, none reaches out of a block by more than Bedrock takes.
  const files = unzip(Buffer.concat(pack.all[0].chunks.map(p => Buffer.from(p.payload))))
  const def = name => plain(((start.block_properties || []).find(b => b.name === 'parlour:' + name) || {}).state || {})
  const met = (t, s) => { const m = /^\(*query\.block_state\('([\w:]+)'\) == '(\w+)'\)*$/.exec(t.trim()); if (!m) throw new Error('condition ' + t); return s[m[1]] === m[2] }
  const looks = (name, s) => {
    const b = def(name), parts = [b.components, ...(b.permutations || []).filter(p => p.condition.split('&&').every(t => t.split('||').some(o => met(o, s)))).map(p => p.components)]
    const last = k => parts.map(p => p && p['minecraft:' + k]).filter(Boolean).pop() || {}
    const id = last('geometry').identifier, file = files[`models/blocks/${String(id).replace('geometry.', '').replace(/\./g, '-')}.geo.json`]
    const cubes = file ? JSON.parse(file)['minecraft:geometry'][0].bones.flatMap(b => b.cubes || []) : []
    const [low, high] = [0, 1, 2].reduce(([l, h], i) => [[...l, Math.min(...cubes.map(q => q.origin[i]))], [...h, Math.max(...cubes.map(q => q.origin[i] + q.size[i]))]], [[], []])
    return { id, turn: last('transformation').RY || 0, n: cubes.length, low, high }
  }
  let seen = []
  try { seen = [['sofa', 2], ['table', 2], ['wardrobe', 2], ['clock', 2], ['statue', 3]].flatMap(([n, k]) => [...Array(k).keys()].map(part => ({ n, part, ...looks(n, { 'flint:facing': 'north', 'flint:part': String(part) }) }))) } catch (e) { seen = [{ error: e.message }] }
  check('each place of a piece of furniture draws its part of the model', seen.length === 11 && new Set(seen.map(g => g.id)).size === 11 && seen.every(g => g.n > 0 && [0, 2].every(i => g.low[i] >= -15 && g.high[i] <= 15) && g.low[1] >= -7 && g.high[1] <= 23), short(seen))
  const icons = (JSON.parse(files['textures/item_texture.json'] || '{}').texture_data || {}), icon = Object.keys(icons).find(k => k.includes('parlour') && k.includes('sofa'))
  const drawn = icon && files[(icons[icon].textures.path || icons[icon].textures) + '.png']
  check('and is a picture in the slot', drawn && pngPixels(drawn), short([icon, Object.keys(icons).slice(0, 8)]))

  const same = (a, b) => a.x === b.x && a.y === b.y && a.z === b.z
  const ids = pos => (c.got.update_block || []).filter(p => same(p.position, pos) && p.layer === 0).map(p => p.block_runtime_id >>> 0)
  const id = (name, s) => blockHashStates('parlour:' + name, Object.fromEntries(Object.entries(s).map(([k, v]) => ['flint:' + k, v]))) >>> 0
  const there = async (p, b) => (await run(`/execute if block ${p.x} ${p.y} ${p.z} ${b}`, 250)).some(t => t.includes('Test passed'))
  const none = { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }
  let held = none
  const hold = async item => {
    c.got.inventory_slot = []
    await run(`/item replace entity BedPlug hotbar.0 with ${item || 'air'}`, 400)
    const slot = item && (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id && p.slot === 0).pop()
    held = slot ? slot.item : none
    c.queue('mob_equipment', { runtime_entity_id: rid, item: held, slot: 0, selected_slot: 0, window_id: 'inventory' }); await sleep(250)
    return !!slot
  }
  const click = async (pos, face, how = {}) => {
    for (let i = 0; i < 3; i++) { input(c, at, { yaw: 0, head_yaw: 0, pitch: 30, ...how }); await sleep(50) }
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: pos, face, hotbar_slot: 0, hand: 'main_hand',
        held_item: held, player_pos: at, click_pos: { x: 0.5, y: face === 1 ? 1 : 0.5, z: face === 1 ? 0.5 : 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(500)
  }
  const got = await hold('parlour:sofa')
  c.got.update_block = []
  await click({ ...first, y: Y - 1 }, 1)
  const sent = [ids(first).pop(), ids(second).pop()], want = [0, 1].map(part => id('sofa', { facing: 'north', part: String(part) }))
  check('a Bedrock player puts a sofa down over two places', got && short(sent) === short(want) && await there(first, 'parlour:sofa[facing=north,part=0]') && await there(second, 'parlour:sofa[facing=north,part=1]'), short([got, sent, want]))

  // Sitting down: a link to something without a look, which holds them where the seat is.
  await hold()
  const link = () => (c.got.set_entity_link || []).map(p => p.link).filter(l => BigInt(l.rider_entity_id) === rid).pop()
  c.got.set_entity_link = []; c.got.add_entity = []; c.got.add_item_entity = []; c.got.set_entity_data = []; c.got.move_player = []
  await click(second, 2)
  const on = link(), seat = on && (c.got.add_entity || []).find(p => BigInt(p.runtime_id) === BigInt(on.ridden_entity_id))
  check('they sit down on the half they clicked', on && on.type !== 0 && seat && Math.abs(seat.position.x - (X + 1.5)) < 0.01 && Math.abs(seat.position.z - (Z + 3.4)) < 0.01, short([on, seat && [seat.entity_type, seat.position]]))
  const flagged = seat && (seat.metadata || []).filter(m => ['flags', 'boundingbox_width', 'boundingbox_height', 'scale'].includes(m.key))
  check('on something nobody sees', seat && (flagged || []).some(m => (m.key === 'flags' && m.value.invisible) || (m.key === 'scale' && +m.value < 0.01)), short(flagged))
  const told = (c.got.set_entity_data || []).filter(p => BigInt(p.runtime_entity_id) === rid).flatMap(p => p.metadata || []).filter(m => m.key === 'rider_seat_position')
  // (Their feet 0.6 below it, as on Java and in a boat.)
  check('at the height of the seat', told.some(m => Math.abs(m.value.y - 1.02) < 0.01), short(told))
  const faced = (c.got.move_player || []).filter(p => BigInt(p.runtime_id) === rid).pop()
  check('and look to its front', faced && Math.abs(Math.abs(faced.head_yaw) - 180) < 0.01, short(faced))
  let r = await run('/invite', 500)
  check('and hear that nobody is there to ask', r.some(t => /nobody here to ask|sits down beside you/.test(t)), short(r))
  c.got.set_entity_link = []
  for (let i = 0; i < 4; i++) { input(c, { ...at, x: X + 1.5, z: Z + 3.4 }, { yaw: 0, head_yaw: 0, pitch: 30, input_data: ['vertical_collision', 'sneaking', 'sneak_down', 'start_sneaking'] }); await sleep(60) }
  await sleep(400)
  const off = link(), stands = await run(`/execute if entity @a[name=BedPlug,x=${X + 1.5},y=${Y},z=${Z + 2.5},distance=..0.3]`)
  check('sneaking gets them up, before the sofa', off && off.type === 0 && stands.some(t => t.includes('Test passed')), short([off, stands, await run('/data get entity BedPlug Pos')]))
  for (let i = 0; i < 3; i++) { input(c, { ...at, x: X + 1.5, z: Z + 2.5 }, { input_data: ['vertical_collision', 'stop_sneaking'] }); await sleep(60) }

  // Dug at its other place, it goes as a whole and drops once.
  await run(`/tp BedPlug ${X + 0.5} ${Y} ${Z + 0.5} 0 30`, 600); await run('/gamemode survival'); await run('/effect give BedPlug resistance 60 4 true')
  c.got.update_block = []; c.got.level_event = []
  const dig = action => input(c, at, { yaw: 0, head_yaw: 0, pitch: 30, block_action: [{ action, position: second, face: 2 }] })
  dig('start_break')
  for (let i = 0; i < 34; i++) { await sleep(50); dig('continue_break') }
  dig('predict_break'); await sleep(600)
  const air = blockHash('minecraft:air')
  check('it is dug as one block', ids(first).pop() === air && ids(second).pop() === air && await there(first, 'air'), short([ids(first), ids(second), air, (c.got.level_event || []).length]))
  await run('/gamemode creative')
  r = await run('/execute if entity @e[type=item,distance=..8]'); const held2 = await run('/clear BedPlug parlour:sofa 0')
  const n = Number((r.map(t => /ount: (\d+)/.exec(t)).find(Boolean) || [0, r.some(t => t.includes('Test passed')) ? 1 : 0])[1]) + Number((held2.map(t => /Found (\d+)/.exec(t)).find(Boolean) || [0, 0])[1])
  check('and drops once', n === 1, short([r, held2]))
  await clean(); await run('/clear'); await run('/gamerule spawn_mobs true'); await run(`/tp BedPlug ${eye.x} ${(eye.y - 1.62).toFixed(2)} ${eye.z}`, 700)
}

async function main() {
  fs.appendFileSync(consoleFile, 'deop BedPlug\n') // a clean start after an earlier run
  await sleep(300)
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedPlug', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  const readPacket = c.readPacket.bind(c)
  c.readPacket = buf => {
    if ((buf[0] & 0x7f) === 63 && buf.length > 1000) skins.push(Buffer.from(buf))
    // (PrimitiveShapes, 328, which the library reads the old way: the texts of text displays.)
    if (buf[0] === 0xc8 && buf[1] === 2) { (c.got.shapes = c.got.shapes || []).push(buf.toString()); (c.got.drawn = c.got.drawn || []).push(...drawn(Buffer.from(buf))); return }
    return readPacket(buf)
  }
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
  })
  c.on('error', e => console.log('ERR', e && e.message))
  // The packs a server with plugins lists are fetched as the game does it, one after the
  // other and piece by piece, instead of bedrock-protocol's own "I have everything".
  const pack = { info: null, all: [], stack: null }
  const write = c.write.bind(c)
  c.write = (name, params) => { if (name !== 'resource_pack_client_response') write(name, params) }
  const answer = (status, name, ids) => write('resource_pack_client_response', { response_status: status, response_status_name: name, resourcepackids: ids || [] })
  c.once('resource_packs_info', p => {
    pack.info = p
    const packs = p.texture_packs || []
    if (packs.length) answer('send_packs', 'downloading', packs.map(t => `${packId(t.uuid)}_${t.version}`))
    else answer('completed', 'resourcepackstackfinished')
  })
  c.on('resource_pack_data_info', p => { pack.all.push({ data: p, chunks: [] }); write('resource_pack_chunk_request', { pack_id: p.pack_id, chunk_index: 0 }) })
  c.on('resource_pack_chunk_data', p => {
    const one = pack.all.find(a => a.data.pack_id === p.pack_id)
    one.chunks.push(p)
    if (one.chunks.length < one.data.chunk_count) write('resource_pack_chunk_request', { pack_id: p.pack_id, chunk_index: one.chunks.length })
    else if (pack.all.length === pack.info.texture_packs.length) answer('have_all_packs', 'downloadingfinished')
  })
  c.once('resource_pack_stack', p => { pack.stack = p; answer('completed', 'resourcepackstackfinished') })
  let start
  // (bedrock-protocol asks for land half a second after it hears of packs, which it may still be
  // downloading then. The game asks once the world begins.)
  c.once('start_game', p => { start = p; c.queue('request_chunk_radius', { chunk_radius: c.viewDistance || 10 }) })
  await new Promise(r => c.once('spawn', r))
  // The game answers the server's latency probes; so does this client, unless muted
  // (bedrock-protocol's own answer is taken out so that it can be).
  c.removeAllListeners('network_stack_latency')
  c.owed = []
  c.on('network_stack_latency', p => {
    if (p.needs_response && c.mute) c.owed.push(p)
    else if (p.needs_response) c.queue('network_stack_latency', { timestamp: p.timestamp, needs_response: 0 })
  })
  await sleep(1200)
  const texts = () => (c.got.text || []).map(t => t.message)
  const run = async (cmd, ms, until) => {
    c.got.text = []
    c.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    if (!until) { await sleep(ms || 400); return texts() }
    // (Until it is said: what is done on a thread of its own takes as long as the machine is busy.)
    for (const end = Date.now() + ms; Date.now() < end && !texts().some(t => t.includes(until));) await sleep(100)
    return texts()
  }
  const chat = async (msg) => {
    c.got.text = []
    c.queue('text', { needs_translation: false, category: 'authored', type: 'chat', source_name: 'BedPlug', message: msg, xuid: '', platform_chat_id: '', has_filtered_message: false })
    await sleep(400)
    return texts()
  }

  const welcome = texts().find(t => t.includes('Welcome, BedPlug!'))
  check('the plugin welcomes a Bedrock player', welcome && welcome.includes('Bedrock Edition'), short(texts()))
  const title = (c.got.set_title || []).find(t => t.type === 'set_title')
  check('the welcome title shows', title && title.text.includes('Hi BedPlug'), short(c.got.set_title))
  const cmds = () => { const l = c.got.available_commands || []; return l.length ? l[l.length - 1].command_data : [] }
  const names = cmds().map(d => d.name)
  check('plugin commands are in the command list', ['hello', 'spawn', 'kit', 'later', 'where', 'whereami', 'plugins'].every(n => names.includes(n)) && !names.includes('setblock-here'), names.join(' '))
  const hello = cmds().find(d => d.name === 'hello')
  check('plugin commands carry their description', hello && hello.description === 'Say hello to someone', short(hello))

  if (names.includes('board')) await noBoard(run)
  let r = await run('/hello')
  check('/hello replies', r.some(t => t.includes('Hello, BedPlug!')), short(r))
  r = await run('/hello Alex')
  check('/hello takes an argument', r.some(t => t.includes('Hello, Alex!')), short(r))
  r = await run('/where')
  check('/where reads the player', r.some(t => t.startsWith('You are at ') && t.includes('Creative')), short(r))

  r = await chat('!psst')
  check('the plugin keeps a message private', r.some(t => t.includes('(only you can see this) psst')) && !r.some(t => t.includes('<BedPlug> !psst')), short(r))
  r = await chat('what the darn')
  check('the plugin rewrites chat', r.some(t => t.includes('<BedPlug> what the d*rn')), short(r))

  c.got.inventory_slot = []
  r = await run('/kit', 800)
  check('/kit gives items', r.some(t => t.includes('You now have 3 diamonds')) && (c.got.inventory_slot || []).length >= 1, short(r) + ' slots ' + (c.got.inventory_slot || []).length)
  r = await run('/later', 1200)
  check('a plugin timer fires', r.some(t => t.includes('Later!')), short(r))

  // Vanilla commands have permission nodes too: one gives a player of level 0 /time.
  check('a player of level 0 has no /time', !cmds().some(d => d.name === 'time'), cmds().length + ' commands')
  fs.appendFileSync(consoleFile, 'perm player BedPlug add minecraft.command.time\n')
  await sleep(900)
  const timeShown = cmds().some(d => d.name === 'time')
  r = await run('/time set day')
  check('minecraft.command.time puts /time in their list, and they may use it', timeShown && r.some(t => t.includes('time marker minecraft:day')), short(r))
  r = await run('/difficulty')
  check('but no other command of level 2', !r.some(t => t.includes('The difficulty is')), short(r))
  fs.appendFileSync(consoleFile, 'perm player BedPlug remove minecraft.command.time\n')
  await sleep(900)
  check('taking it back takes /time away', !cmds().some(d => d.name === 'time'), cmds().length + ' commands')
  fs.appendFileSync(consoleFile, 'perm player BedPlug add minecraft.command.time for 3s\n')
  await sleep(1200)
  const forNow = cmds().some(d => d.name === 'time')
  await sleep(3500)
  check('given for three seconds, it goes by itself', forNow && !cmds().some(d => d.name === 'time'), forNow + ' ' + cmds().length + ' commands')

  // (No slime comes up from the flat land behind who stands still.)
  fs.appendFileSync(consoleFile, 'op BedPlug\ngamerule spawn_mobs false\nkill @e[type=slime]\n')
  await sleep(900)
  check('/op adds the operator command', cmds().some(d => d.name === 'setblock-here'), cmds().map(d => d.name).filter(n => !['hello'].includes(n)).length + ' commands')
  r = await run('/setblock-here minecraft:glass')
  check('the plugin sets and reads blocks', r.some(t => t.includes('Now minecraft:glass')), short(r))
  // A refusal from the server's owner takes the command from an operator, here too.
  fs.appendFileSync(consoleFile, 'perm player BedPlug add -showcase.setblock\n')
  await sleep(900)
  const without = !cmds().some(d => d.name === 'setblock-here') && cmds().some(d => d.name === 'hello')
  r = await run('/setblock-here minecraft:stone')
  check('a refusal in /perm takes a command from an operator', without && !r.some(t => t.includes('Now minecraft:stone')), short(r))
  fs.appendFileSync(consoleFile, 'perm player BedPlug remove -showcase.setblock\n')
  await sleep(900)
  check('and taking the refusal back returns it', cmds().some(d => d.name === 'setblock-here'), cmds().length + ' commands')

  // Protected gold block: a creative break is cancelled and the block stays.
  const eye = start.player_position
  const bx = Math.floor(eye.x) + 1, by = Math.floor(eye.y - 1.62) - 1, bz = Math.floor(eye.z)
  await run(`/setblock ${bx} ${by} ${bz} minecraft:gold_block`)
  for (let i = 0; i < 4; i++) { input(c, eye); await sleep(50) }
  c.got.text = []; c.got.update_block = []
  input(c, eye, { block_action: [{ action: 'start_break', position: { x: bx, y: by, z: bz }, face: 1 }] })
  for (let i = 0; i < 6; i++) { input(c, eye); await sleep(50) }
  await sleep(300)
  const tip = (c.got.text || []).find(t => t.type === 'tip' && t.message.includes('Gold blocks are protected'))
  const back = (c.got.update_block || []).some(p => p.position.x === bx && p.position.y === by && p.position.z === bz)
  check('breaking a gold block is cancelled', tip && back, short(c.got.text) + ' ' + short(c.got.update_block))
  r = await run(`/execute if block ${bx} ${by} ${bz} minecraft:gold_block`)
  check('the gold block is still there', r.some(t => t.includes('Test passed')), short(r))

  // No TNT: clicking the top of the ground block next to it.
  await run('/clear')
  c.got.inventory_slot = []
  await run('/give BedPlug minecraft:tnt', 600)
  const slotPk = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id !== 0).pop()
  const held = slotPk ? slotPk.item : { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }
  c.got.text = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: bx, y: by + 1, z: bz + 1 }, face: 1, hotbar_slot: slotPk ? slotPk.slot : 0, hand: 'main_hand',
      held_item: held, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(500)
  const noTnt = texts().some(t => t.includes('No TNT here!'))
  r = await run(`/execute if block ${bx} ${by + 2} ${bz + 1} minecraft:air`)
  check('placing TNT is cancelled', noTnt && r.some(t => t.includes('Test passed')), short(texts()) + ' ' + short(r))

  r = await run('/plugins', 5000, 'showcase')
  check('/plugins lists the plugin', r.some(t => t.includes('showcase 0.1.0')), short(r))
  const there = [...r], has = name => there.some(t => t.includes(name)) && (!only.length || only.includes(name))
  await run(`/tp BedPlug ${bx + 15} ${by + 3} ${bz + 15}`, 500)
  c.got.move_player = []
  r = await run('/spawn', 600)
  const mv = (c.got.move_player || []).pop()
  check('/spawn teleports', r.some(t => t.includes('Whoosh!')) && mv && Math.abs(mv.position.x - (bx + 15)) > 5, short(r) + ' ' + short(mv && mv.position))

  if (has('warden')) await warden(c, run, texts, bx, Math.round(eye.y - 1.62), bz)
  if (has('gems')) await gems(c, run, pack, eye, start)
  if (has('menus')) { await menus(c, run); await shop(c, run); await openMenus(c, run); await notices(c, run) }
  if (has('bank')) await bank(c, run)
  if (has('atlas')) await atlas(c, run, pack, eye)
  if (has('staff')) await staff(c, run)
  if (has('herald')) await news(c, run, eye, BigInt(start.runtime_entity_id))
  if (has('hunt')) await hunt(c, run, eye, BigInt(start.runtime_entity_id))
  if (has('scout')) await scout(c, run, eye)
  if (has('duel')) await duel(c, run, eye, BigInt(start.runtime_entity_id))
  if (has('market')) await market(c, run, eye, BigInt(start.runtime_entity_id))
  if (has('arena')) await worlds(c, run)
  if (has('Fortune')) await fortune(c, run, eye, BigInt(start.runtime_entity_id))
  if (has('quiz')) await quiz(c, run, chat)
  if (has('graves')) await graves(c, run, eye, BigInt(start.runtime_entity_id))
  if (has('locks')) await locks(c, run, eye)
  if (has('smithy')) await smithy(c, run, eye)
  if (has('runes')) await runes(c, run, eye, BigInt(start.runtime_entity_id))
  if (has('vats')) await vats(c, run, pack, eye, start)
  if (has('rigging')) { await rigging(c, run, pack, eye, start); await fixings(c, run, pack, eye, start) }
  if (has('tongues')) await tongues(c, run, pack, eye)
  if (has('almanac')) await almanac(c, run)
  if (has('survey')) await survey(c, run)
  if (has('realms')) await realms(c, run)
  if (has('mason')) await mason(c, run, BigInt(start.runtime_entity_id))
  if (has('warps')) await warps(c, run, cmds)
  if (has('hub')) await hub(c, run, cmds)
  if (has('afk')) await away(c, run)
  if (has('quarry')) await quarry(c, run, eye, has('staff'))
  if (has('quests')) await quests(c, run, eye)
  if (has('agenda')) await agenda(c, run)
  if (has('cinema')) await cinema(c, run, eye)
  if (has('masks')) await masks(c, run, eye)
  if (has('wardrobe')) await wardrobe(c, run)
  if (has('gallery')) await gallery(c, run, eye)
  if (has('sheriff')) await sheriff(c, run)
  if (has('kennel')) await kennel(c, run, eye)
  if (has('brawl')) await brawl(c, run, eye)
  if (has('party')) await party(c, run, pack, eye)
  if (has('board') && there.some(t => t.includes('bank'))) await board(c, run, chat, BigInt(start.runtime_entity_id))
  if (has('garrison')) await garrison(c, run, eye, BigInt(start.runtime_entity_id))
  if (has('watchman')) await watchman(c, run, eye, BigInt(start.runtime_entity_id))
  if (has('parlour')) await parlour(c, run, pack, eye, start)
  if (has('claims')) await claims(c, run, eye)
  if (has('votes')) await votes(c, run)
  if (has('wagon')) await wagon(c, run)
  if (has('bakery')) await care(c, run, cmds)

  report()
  c.close()
  process.exit(0)
}
function report () {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' -- ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
}
// What was found out so far is told even if the player falls over.
process.on('uncaughtException', e => { report(); console.log('FAIL ' + (e.stack || e)); process.exit(1) })
process.on('unhandledRejection', e => { report(); console.log('FAIL ' + ((e && e.stack) || e)); process.exit(1) })
main()
setTimeout(() => { report(); console.log('TIMEOUT'); process.exit(1) }, 1200000)
