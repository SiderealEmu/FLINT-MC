// Bedrock plugin check: a Bedrock player on a server running the showcase plugin
// (plugin-sdk/examples/showcase) gets what the plugin does, with nothing installed on the
// client: welcome message and title, plugin commands in the command list (with their
// descriptions), replies, the chat filter, protected gold blocks, no TNT, timers, /plugins.
// The server runs in creative mode on a flat world, reading console commands from a file:
//   node bplugin.js <port> <console file>      (appends "op BedPlug" to it partway through)
// With the warden plugin (plugin-sdk/examples/warden) loaded as well, it also checks the
// world side of the API on Bedrock: refused logins, homes kept in the plugin's store,
// sounds, mobs, rich items, effects, containers, particles, sneaking, dropped items and
// messages between plugins.
// With the gems plugin (plugin-sdk/examples/gems) too, it checks items of a plugin's own:
// the pack Flint builds comes over the game connection piece by piece, the items are in
// the item list and the creative inventory, and arrive under their own ids.
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const zlib = require('zlib')
const crypto = require('crypto')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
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

// The gems plugin's items, as a Bedrock player gets them: real items of their own, with
// the pack that draws them sent over the game connection.
async function gems(c, run, pack, eye) {
  const tips = () => (c.got.text || []).filter(t => t.type === 'tip' || t.type === 'jukebox_popup' || t.type === 'popup').map(t => t.message)
  const listed = ((pack.info && pack.info.texture_packs) || [])[0]
  check('the server lists its pack while a Bedrock player joins', listed && /^[0-9a-f-]{36}$/.test(listed.uuid) && listed.version === '1.0.0' && pack.info.must_accept === false && listed.cdn_url === '', short(pack.info))
  if (!listed) return
  const id = packId(listed.uuid)
  const zip = Buffer.concat(pack.chunks.map(p => Buffer.from(p.payload)))
  const sum = crypto.createHash('sha256').update(zip).digest('hex')
  const d = pack.data || {}
  check('the pack arrives whole over the game connection', Number(d.size) === zip.length && Number(listed.size) === zip.length && Buffer.from(d.hash || []).toString('hex') === sum &&
    d.pack_type === 'resources' && d.pack_id === `${id}_${listed.version}` && pack.chunks.length === d.chunk_count && pack.chunks.every((p, i) => p.chunk_index === i),
    short(Object.assign({}, d, { hash: Buffer.from(d.hash || []).toString('hex') })) + ' got ' + zip.length + ' bytes in ' + pack.chunks.length + ' piece(s), sha256 ' + sum)
  let files = {}, manifest = {}, atlas = {}
  try { files = unzip(zip); manifest = JSON.parse(files['manifest.json']); atlas = JSON.parse(files['textures/item_texture.json']) } catch (e) { console.log('ERR pack', e.message) }
  check('the pack is the one the server listed', manifest.format_version === 2 && manifest.header && manifest.header.uuid === id && manifest.header.version.join('.') === listed.version &&
    manifest.modules.length === 1 && manifest.modules[0].type === 'resources', short(manifest))
  const png = n => files[n] && files[n].subarray(0, 8).toString('hex') === '89504e470d0a1a0a'
  const lang = String(files['texts/en_US.lang'] || '')
  check('each item has its picture and name in the pack', atlas.texture_name === 'atlas.items' && atlas.texture_data && ['ruby', 'wand'].every(n => atlas.texture_data[`gems:${n}`] &&
    atlas.texture_data[`gems:${n}`].textures === `textures/items/gems/${n}` && png(`textures/items/gems/${n}.png`)) && lang.includes('item.gems:ruby.name=Ruby') && lang.includes('item.gems:wand.name=Magic Wand'),
    short(Object.keys(files)) + ' ' + short(atlas) + ' ' + short(lang))
  const stacked = (pack.stack && pack.stack.resource_packs) || []
  check('the pack goes on the stack of packs to use', stacked.length === 1 && stacked[0].uuid === id && stacked[0].version === listed.version && pack.stack.must_accept === false, short(pack.stack))

  // The item list every Bedrock player gets: vanilla's items and the plugin's two.
  const reg = ((c.got.item_registry || [])[0] || {}).itemstates || []
  const ruby = reg.find(i => i.name === 'gems:ruby'), wand = reg.find(i => i.name === 'gems:wand')
  const ids = new Set(reg.map(i => i.runtime_id))
  check('the plugin items are real Bedrock items of their own', ruby && wand && ruby.component_based && wand.component_based && ruby.runtime_id !== wand.runtime_id && ids.size === reg.length && reg.length > 2000,
    reg.length + ' items, ' + ids.size + ' ids ' + short(ruby && { id: ruby.runtime_id, c: ruby.component_based, v: ruby.version }) + ' ' + short(wand && { id: wand.runtime_id, c: wand.component_based, v: wand.version }))
  if (!ruby || !wand) return
  const full = v => JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)
  const rc = full(ruby.nbt), wc = full(wand.nbt)
  check('they carry their picture, name, stack size and look', rc.includes('"minecraft:icon"') && rc.includes('"gems:ruby"') && rc.includes('"Ruby"') && wc.includes('"gems:wand"') && wc.includes('"Magic Wand"') &&
    wc.includes('"minecraft:hand_equipped"') && wc.includes('"minecraft:glint"') && wc.includes('"minecraft:max_stack_size"') && !rc.includes('"minecraft:glint"'), wc.slice(0, 900))
  const creative = ((c.got.creative_content || [])[0] || {}).items || []
  const offered = id => creative.some(e => e.item && e.item.network_id === id)
  check('they are in the creative inventory', offered(ruby.runtime_id) && offered(wand.runtime_id), creative.length + ' creative items')

  // /gems hands them out under those ids.
  await run('/clear')
  c.got.inventory_slot = []
  let r = await run('/gems', 900)
  const got = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id !== 0)
  const wandSlot = got.filter(p => p.item.network_id === wand.runtime_id).pop(), rubySlot = got.filter(p => p.item.network_id === ruby.runtime_id).pop()
  check("/gems gives the plugin's items under their own ids", r.some(t => t.includes('A magic wand and 8 rubies')) && wandSlot && wandSlot.item.count === 1 && rubySlot && rubySlot.item.count === 8,
    short(r) + ' ' + short(got.map(p => [p.slot, p.item.network_id, p.item.count])))
  r = await run('/gems count')
  check('the plugin finds its items in an inventory by id', r.some(t => t.includes('You hold 8 rubies')), short(r))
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
  check('/report reads the server and the world', r.some(t => t.includes('for Java 26.4.1 and Bedrock') && /plugins: (\w+,)*showcase,warden/.test(t) && t.includes('biome minecraft:')), short(r))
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
}

async function main() {
  fs.appendFileSync(consoleFile, 'deop BedPlug\n') // a clean start after an earlier run
  await sleep(300)
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedPlug', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
  })
  c.on('error', e => console.log('ERR', e && e.message))
  // The pack a server with plugin items lists is fetched as the game does it, piece by
  // piece, instead of bedrock-protocol's own "I have everything".
  const pack = { info: null, data: null, chunks: [], stack: null }
  const write = c.write.bind(c)
  c.write = (name, params) => { if (name !== 'resource_pack_client_response') write(name, params) }
  const answer = (status, name, ids) => write('resource_pack_client_response', { response_status: status, response_status_name: name, resourcepackids: ids || [] })
  c.once('resource_packs_info', p => {
    pack.info = p
    const packs = p.texture_packs || []
    if (packs.length) answer('send_packs', 'downloading', packs.map(t => `${packId(t.uuid)}_${t.version}`))
    else answer('completed', 'resourcepackstackfinished')
  })
  c.on('resource_pack_data_info', p => { pack.data = p; write('resource_pack_chunk_request', { pack_id: p.pack_id, chunk_index: 0 }) })
  c.on('resource_pack_chunk_data', p => {
    pack.chunks.push(p)
    if (pack.chunks.length < pack.data.chunk_count) write('resource_pack_chunk_request', { pack_id: p.pack_id, chunk_index: pack.chunks.length })
    else answer('have_all_packs', 'downloadingfinished')
  })
  c.once('resource_pack_stack', p => { pack.stack = p; answer('completed', 'resourcepackstackfinished') })
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  await sleep(1200)
  const texts = () => (c.got.text || []).map(t => t.message)
  const run = async (cmd, ms) => {
    c.got.text = []
    c.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(ms || 400)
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

  fs.appendFileSync(consoleFile, 'op BedPlug\n')
  await sleep(900)
  check('/op adds the operator command', cmds().some(d => d.name === 'setblock-here'), cmds().map(d => d.name).filter(n => !['hello'].includes(n)).length + ' commands')
  r = await run('/setblock-here minecraft:glass')
  check('the plugin sets and reads blocks', r.some(t => t.includes('Now minecraft:glass')), short(r))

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

  r = await run('/plugins')
  check('/plugins lists the plugin', r.some(t => t.includes('showcase 0.1.0')), short(r))
  await run(`/tp BedPlug ${bx + 15} ${by + 3} ${bz + 15}`, 500)
  c.got.move_player = []
  r = await run('/spawn', 600)
  const mv = (c.got.move_player || []).pop()
  check('/spawn teleports', r.some(t => t.includes('Whoosh!')) && mv && Math.abs(mv.position.x - (bx + 15)) > 5, short(r) + ' ' + short(mv && mv.position))

  if ((await run('/plugins')).some(t => t.includes('warden'))) await warden(c, run, texts, bx, Math.round(eye.y - 1.62), bz)
  if ((await run('/plugins')).some(t => t.includes('gems'))) await gems(c, run, pack, eye)

  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' -- ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.close()
  process.exit(0)
}
main()
setTimeout(() => { console.log('TIMEOUT'); process.exit(1) }, 120000)
