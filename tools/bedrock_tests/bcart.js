// Bedrock minecarts against a creative-mode Flint with RCON on: every kind of cart shows up
// as Bedrock expects it (raised 0.35; furnace, spawner and command block carts as plain carts
// carrying their block), tapping a cart seats the player, the stick rolls it along its rails,
// leaving unlinks the player, a chest cart and a hopper cart open their own containers and
// keep what a stack request puts in, a command block cart opens its screen for an operator
// and takes the command the screen sends back, a TNT cart lit by an activator rail shows its fuse, and hits wobble
// a cart before a creative hit takes it away.
// usage: node bcart.js <bedrock port> <rcon port> [rcon password]
const bedrock = require('bedrock-protocol')
const net = require('net')
const port = +process.argv[2], rconPort = +process.argv[3], rconPass = process.argv[4] || 'parity'
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail === undefined ? '' : detail]) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

function rconClient() {
  const s = net.connect(rconPort, '127.0.0.1')
  let buf = Buffer.alloc(0), id = 0
  const waiting = new Map()
  s.on('data', d => {
    buf = Buffer.concat([buf, d])
    while (buf.length >= 4 && buf.length >= buf.readInt32LE(0) + 4) {
      const n = buf.readInt32LE(0), rid = buf.readInt32LE(4), body = buf.slice(12, n + 2).toString()
      buf = buf.slice(n + 4)
      const w = waiting.get(rid)
      if (w) { waiting.delete(rid); w(body) }
    }
  })
  const send = (kind, text) => new Promise(resolve => {
    const b = Buffer.from(text + '\0\0'), h = Buffer.alloc(12)
    h.writeInt32LE(b.length + 8, 0); h.writeInt32LE(++id, 4); h.writeInt32LE(kind, 8)
    waiting.set(id, resolve); s.write(Buffer.concat([h, b]))
  })
  return { login: () => send(3, rconPass), cmd: t => send(2, t), close: () => s.end() }
}
const nums = t => (String(t).split('entity data: ')[1] || '').match(/-?\d+(\.\d+)?([eE][-+]?\d+)?/g)?.map(Number) || []

const name = 'BedCart'
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })
const since = (n, i) => (got[n] || []).slice(i)
const count = n => (got[n] || []).length

// What the client says every tick.
const st = { pos: null, move: { x: 0, z: 0 }, flags: [], vehicleRot: undefined, predicted: undefined }
let tick = 0n
function input() {
  c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: st.pos, move_vector: st.move, head_yaw: 0,
    input_data: ['vertical_collision', ...st.flags], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: st.vehicleRot, predicted_vehicle: st.predicted,
    analogue_move_vector: st.move, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: st.move,
  })
}

let reqId = -1
async function request(actions) {
  const id = reqId; reqId -= 2
  c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
  for (let i = 0; i < 40; i++) {
    const r = (got.item_stack_response || []).flatMap(p => p.responses).find(r => r.request_id === id)
    if (r) return r
    await sleep(25)
  }
  return null
}
const slotOf = (r, container, index) => { const g = r && r.containers && r.containers.find(g => g.slot_type.container_id === container); return g && g.slots.find(s => s.slot === index) }

function finish() {
  let ok = true
  for (const [n, pass, v] of results) { console.log((pass ? 'PASS ' : 'FAIL ') + n + (v === '' ? '' : ' ' + v)); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}

c.once('spawn', async () => {
  const sg = got.start_game[0]
  const me = BigInt(sg.runtime_entity_id)
  c.queue('set_local_player_as_initialized', { runtime_entity_id: sg.runtime_entity_id })
  st.pos = { ...sg.player_position }
  setInterval(input, 50)
  const rcon = rconClient()
  await rcon.login()
  await sleep(1200)
  const fx = Math.floor(sg.player_position.x), fy = Math.round(sg.player_position.y - 1.62), fz = Math.floor(sg.player_position.z)
  await rcon.cmd(`gamemode creative ${name}`)
  await rcon.cmd('kill @e[type=!player]')
  await rcon.cmd(`fill ${fx - 3} ${fy} ${fz - 3} ${fx + 12} ${fy + 4} ${fz + 12} air`)
  await rcon.cmd(`tp ${name} ${fx + 0.5} ${fy} ${fz + 0.5}`)
  await sleep(500)
  st.pos = { x: fx + 0.5, y: fy + 1.62, z: fz + 0.5 }

  const adds = type => (got.add_entity || []).filter(p => p.entity_type === type)
  const meta = (p, key) => { const m = (p.metadata || []).find(m => m.key === key); return m && m.value }
  const datas = id => (got.set_entity_data || []).filter(p => BigInt(p.runtime_entity_id) === id)
  const lastData = (id, key) => { const m = datas(id).flatMap(p => p.metadata).filter(m => m.key === key); return m.length ? m[m.length - 1].value : undefined }
  const links = () => (got.set_entity_link || []).map(p => p.link)
  const tap = (id, action) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: id, action_type: action, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: st.pos, click_pos: { x: 0, y: 0, z: 0 } } } })
  const posOf = async tag => nums(await rcon.cmd(`data get entity @e[tag=${tag},limit=1] Pos`))
  const blockIds = {}
  const blockAt = (x, y, z) => { const u = (got.update_block || []).filter(p => p.position.x === x && p.position.y === y && p.position.z === z && p.layer === 0).pop(); return u && u.block_runtime_id }

  await rcon.cmd(`op ${name}`)
  // The blocks the cart kinds carry, as the client knows them in the world.
  await rcon.cmd(`setblock ${fx - 2} ${fy} ${fz} furnace[facing=north,lit=false]`)
  await rcon.cmd(`setblock ${fx - 2} ${fy} ${fz + 2} spawner`)
  await rcon.cmd(`setblock ${fx - 2} ${fy} ${fz + 4} command_block[facing=north,conditional=false]`)
  await rcon.cmd(`fill ${fx + 2} ${fy} ${fz - 1} ${fx + 2} ${fy} ${fz + 12} rail[shape=north_south]`)
  await sleep(500)
  blockIds.furnace = blockAt(fx - 2, fy, fz); blockIds.spawner = blockAt(fx - 2, fy, fz + 2); blockIds.command = blockAt(fx - 2, fy, fz + 4)
  await rcon.cmd(`fill ${fx - 2} ${fy} ${fz} ${fx - 2} ${fy} ${fz + 4} air`)

  // ---- How each kind looks. ----
  const kinds = ['chest_minecart', 'hopper_minecart', 'tnt_minecart', 'furnace_minecart', 'command_block_minecart', 'spawner_minecart']
  await rcon.cmd(`summon minecart ${fx + 2.5} ${fy + 0.0625} ${fz + 0.5} {Tags:["c0"]}`)
  for (let i = 0; i < kinds.length; i++) await rcon.cmd(`summon ${kinds[i]} ${fx + 5.5} ${fy} ${fz + 0.5 + 2 * i} {Tags:["k${i}"]}`)
  await sleep(900)
  const at = (x, z) => (got.add_entity || []).find(p => Math.abs(p.position.x - x) < 0.01 && Math.abs(p.position.z - z) < 0.01)
  const plain = at(fx + 2.5, fz + 0.5)
  const shown = kinds.map((k, i) => at(fx + 5.5, fz + 0.5 + 2 * i))
  check('every kind of cart appears', plain && shown.every(p => p), short((got.add_entity || []).map(p => [p.entity_type, p.position])))
  if (!plain || !shown.every(p => p)) return finish()
  const [chest, hopper, tnt, furnace, command, spawner] = shown
  check('as the Bedrock entities (furnace and spawner carts are plain carts)',
    plain.entity_type === 'minecraft:minecart' && chest.entity_type === 'minecraft:chest_minecart' && hopper.entity_type === 'minecraft:hopper_minecart' && tnt.entity_type === 'minecraft:tnt_minecart' &&
    furnace.entity_type === 'minecraft:minecart' && command.entity_type === 'minecraft:command_block_minecart' && spawner.entity_type === 'minecraft:minecart', short([plain, ...shown].map(p => p.entity_type)))
  const cart = BigInt(plain.runtime_id)
  check('raised 0.35 above where Java has it', Math.abs(plain.position.y - (fy + 0.0625 + 0.35)) < 1e-4 && Math.abs(chest.position.y - (fy + 0.35)) < 1e-4, short([plain.position, chest.position]))
  check('a plain cart carries no block', meta(plain, 'minecart_has_display') === 0, short(meta(plain, 'minecart_has_display')))
  const disp = p => [meta(p, 'minecart_has_display'), meta(p, 'minecart_display_block'), meta(p, 'minecart_display_offset')]
  check('a furnace cart carries a furnace', blockIds.furnace !== undefined && short(disp(furnace)) === short([1, blockIds.furnace, 6]), short([disp(furnace), blockIds.furnace]))
  check('a spawner cart carries a spawner', blockIds.spawner !== undefined && short(disp(spawner)) === short([1, blockIds.spawner, 6]), short([disp(spawner), blockIds.spawner]))
  check('a command block cart carries the orange command block', blockIds.command !== undefined && short(disp(command)) === short([1, blockIds.command, 6]), short([disp(command), blockIds.command]))
  check('a whole cart (strength 40, no wobble)', meta(plain, 'health') === 40 && meta(plain, 'hurt_time') === 0, short([meta(plain, 'health'), meta(plain, 'hurt_time')]))
  const cont = p => [meta(p, 'container_type'), meta(p, 'container_base_size')]
  check('chest and hopper carts name their containers (types 10 and 11)', short(cont(chest)) === short([10, 27]) && short(cont(hopper)) === short([11, 5]), short([cont(chest), cont(hopper)]))
  check('a command block cart can be edited (container type 16, command block enabled)', short(cont(command)) === short([16, 1]) && meta(command, 'has_command_block') === 1, short([cont(command), meta(command, 'has_command_block')]))

  // ---- Getting in, rolling, getting out. ----
  const stand = async (x, z) => { await rcon.cmd(`tp ${name} ${x} ${fy} ${z}`); await sleep(350); st.pos = { x, y: fy + 1.62, z } }
  await stand(fx + 1.2, fz + 0.5)
  let nl = count('set_entity_link')
  tap(cart, 'interact'); await sleep(500)
  const link = links().slice(nl).find(l => BigInt(l.ridden_entity_id) === cart && BigInt(l.rider_entity_id) === me)
  check('tapping the cart seats the player (rider link)', link && link.type === 1, short(links().slice(nl)))
  const seat = lastData(me, 'rider_seat_position')
  // Mojang's server: 0.2 under the cart's origin, and a player's eyes 1.22 above that.
  check('with the seat Mojang\'s server gives it', seat && Math.abs(seat.x) < 1e-3 && Math.abs(seat.z) < 1e-3 && Math.abs(seat.y - 1.02) < 1e-3, short(seat))
  check('and a free look around', !lastData(me, 'rider_rotation_locked'), short(lastData(me, 'rider_rotation_locked')))
  let from = await posOf('c0')
  const nmi = [count('move_entity'), count('move_entity_delta')]
  st.move = { x: 0, z: 1 }
  await sleep(3000)
  st.move = { x: 0, z: 0 }
  await sleep(200)
  let to = await posOf('c0')
  check('pushing the stick forward rolls the cart along its rails', to[2] - from[2] > 0.3 && Math.abs(to[0] - from[0]) < 1e-6, short([from, to]))
  const seen = [...since('move_entity', nmi[0]), ...since('move_entity_delta', nmi[1])].filter(p => BigInt(p.runtime_entity_id) === cart)
  check('and the client is shown it moving', seen.length > 5, `${seen.length}`)
  nl = count('set_entity_link')
  const np = count('move_player')
  c.queue('interact', { action_id: 'leave_vehicle', target_entity_id: cart, has_position: false })
  await sleep(500)
  const off = links().slice(nl).find(l => BigInt(l.ridden_entity_id) === cart && BigInt(l.rider_entity_id) === me)
  check('leaving the cart removes the link', off && off.type === 0, short(links().slice(nl)))
  const put = since('move_player', np).filter(p => BigInt(p.runtime_id) === me).pop()
  check('and sets the player down', put && Math.abs(put.position.y - 1.62 - fy) < 0.6, short(put && put.position))
  if (put) st.pos = { ...put.position }

  // ---- A chest cart and a hopper cart. ----
  await stand(fx + 4.2, fz + 0.5)
  let no = count('container_open'), ni = count('inventory_content')
  tap(BigInt(chest.runtime_id), 'interact'); await sleep(500)
  let o = since('container_open', no)[0]
  check('a tap opens a chest cart as a chest of the cart', o && BigInt(o.runtime_entity_id) === BigInt(chest.runtime_id) && (o.window_type === 'container' || o.window_type === 0), short(o))
  if (!o) return finish()
  let content = since('inventory_content', ni).find(p => p.window_id === o.window_id)
  check('with its 27 slots', content && content.input.length === 27, short(content && content.input.length))
  const reg = got.item_registry && got.item_registry[0]
  const ids = {}
  for (const e of (reg && reg.itemstates) || []) ids[e.name] = e.runtime_id
  const dirt = got.creative_content[0].items.find(x => x.item.network_id === ids['minecraft:dirt'])
  let r = await request([{ type_id: 'craft_creative', legacy_type_id: 12, item_id: dirt.entry_id, times_crafted: 1 },
    { type_id: 'take', legacy_type_id: 0, count: 5, source: slot('creative_output', 50, 0), destination: slot('hotbar', 1, 0) }])
  let inHand = slotOf(r, 'hotbar', 1)
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 3, source: slot('hotbar', 1, inHand && inHand.item_stack_id), destination: slot('container', 3, 0) }])
  check('3 dirt go into the chest', r && r.status === 'ok' && slotOf(r, 'container', 3) && slotOf(r, 'container', 3).count === 3, short(r))
  inHand = slotOf(r, 'hotbar', 1)
  let saved = await rcon.cmd('data get entity @e[tag=k0,limit=1] Items')
  check('and are in the cart on the server', saved.includes('minecraft:dirt') && saved.includes('Slot: 3b') && /count: 3\b/.test(saved), saved)
  c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false }); await sleep(300)
  await stand(fx + 4.2, fz + 2.5)
  no = count('container_open'); ni = count('inventory_content')
  tap(BigInt(hopper.runtime_id), 'interact'); await sleep(500)
  o = since('container_open', no)[0]
  content = o && since('inventory_content', ni).find(p => p.window_id === o.window_id)
  check('a hopper cart opens as a hopper of 5 slots', o && BigInt(o.runtime_entity_id) === BigInt(hopper.runtime_id) && (o.window_type === 'hopper' || o.window_type === 8) && content && content.input.length === 5, short([o, content && content.input.length]))
  if (o) {
    r = await request([{ type_id: 'place', legacy_type_id: 1, count: 2, source: slot('hotbar', 1, inHand && inHand.item_stack_id), destination: slot('container', 4, 0) }])
    saved = await rcon.cmd('data get entity @e[tag=k1,limit=1] Items')
    check('2 dirt go into its last slot', r && r.status === 'ok' && saved.includes('minecraft:dirt') && saved.includes('Slot: 4b') && /count: 2\b/.test(saved), short([r && r.status, saved]))
    c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false }); await sleep(300)
  }

  // ---- A command block cart. ----
  await stand(fx + 4.2, fz + 8.5)
  no = count('container_open')
  tap(BigInt(command.runtime_id), 'interact'); await sleep(500)
  o = since('container_open', no)[0]
  check('an operator in creative gets the command block screen', o && BigInt(o.runtime_entity_id) === BigInt(command.runtime_id) && (o.window_type === 'command_block' || o.window_type === 16), short(o))
  c.queue('command_block_update', { is_block: false, minecart_entity_runtime_id: command.runtime_id, command: 'say rolling', last_output: '', name: '', filtered_name: '', should_track_output: true, tick_delay: 0, execute_on_first_tick: false, last_output_is_raw_message: false })
  await sleep(500)
  saved = await rcon.cmd('data get entity @e[tag=k4,limit=1] Command')
  check('and the command it sends back is the cart\'s', saved.includes('say rolling'), saved)
  check('which every viewer is told', lastData(BigInt(command.runtime_id), 'command_block_command') === 'say rolling', short(lastData(BigInt(command.runtime_id), 'command_block_command')))
  if (o) { c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false }); await sleep(300) }
  await rcon.cmd(`deop ${name}`)
  await sleep(200)
  no = count('container_open')
  tap(BigInt(command.runtime_id), 'interact'); await sleep(500)
  check('someone who is not an operator gets no screen', since('container_open', no).length === 0, short(since('container_open', no)))
  c.queue('command_block_update', { is_block: false, minecart_entity_runtime_id: command.runtime_id, command: 'say sneaky', last_output: '', name: '', filtered_name: '', should_track_output: true, tick_delay: 0, execute_on_first_tick: false, last_output_is_raw_message: false })
  await sleep(400)
  saved = await rcon.cmd('data get entity @e[tag=k4,limit=1] Command')
  check('and cannot set the command', saved.includes('say rolling') && !saved.includes('sneaky'), saved)

  // ---- A TNT cart on an activator rail that goes live. ----
  await rcon.cmd(`setblock ${fx + 9} ${fy} ${fz + 2} activator_rail[shape=north_south]`)
  const na = count('add_entity')
  await rcon.cmd(`summon tnt_minecart ${fx + 9.5} ${fy + 0.0625} ${fz + 2.5} {Tags:["lit"]}`)
  await sleep(600)
  const litAdd = since('add_entity', na).find(p => p.entity_type === 'minecraft:tnt_minecart')
  const nf = litAdd ? datas(BigInt(litAdd.runtime_id)).length : 0
  await rcon.cmd(`setblock ${fx + 9} ${fy} ${fz + 1} redstone_block`)
  await sleep(500)
  // Its fuse, counting down from 79 a tick at a time.
  const burnt = litAdd ? datas(BigInt(litAdd.runtime_id)).slice(nf).flatMap(p => p.metadata).filter(m => m.key === 'fuse_length' || m.key === 'fuse_time' || m.key === 55).map(m => m.value) : []
  const fuse = await rcon.cmd('data get entity @e[tag=lit,limit=1] fuse')
  check('a TNT cart on an activator rail that goes live shows its fuse burn', burnt[0] === 79 && burnt.length > 2 && burnt.every((v, i) => v === 79 - i), short([litAdd && litAdd.runtime_id, burnt, fuse]))
  await rcon.cmd('kill @e[tag=lit]')
  await rcon.cmd(`fill ${fx + 9} ${fy} ${fz + 1} ${fx + 9} ${fy} ${fz + 2} air`)

  // ---- Hits. ----
  await stand(fx + 1.2, fz + 0.5)
  to = await posOf('c0')
  await stand(fx + 1.2, to[2])
  await rcon.cmd(`gamemode survival ${name}`)
  await sleep(300)
  let nd = datas(cart).length
  tap(cart, 'attack'); await sleep(300)
  const hurt = datas(cart).slice(nd).flatMap(p => p.metadata)
  const wob = hurt.filter(m => m.key === 'health').map(m => m.value), dmg = hurt.filter(m => m.key === 'hurt_time').map(m => m.value)
  check('a survival hit wobbles the cart (what is left of its strength, and nine steps of shaking)', wob[0] > 0 && wob[0] < 40 && dmg[0] === 9 && dmg.every((v, i) => v === 9 - i), short([wob, dmg]))
  await rcon.cmd(`gamemode creative ${name}`)
  await sleep(300)
  const nr = count('remove_entity')
  tap(cart, 'attack'); await sleep(500)
  check('a creative hit removes the cart', since('remove_entity', nr).some(p => BigInt(p.entity_id_self) === cart), short(since('remove_entity', nr)))
  await rcon.cmd('kill @e[type=!player]')
  await sleep(200)
  await rcon.cmd('kill @e[type=item]')
  await rcon.cmd(`fill ${fx + 2} ${fy} ${fz - 1} ${fx + 2} ${fy} ${fz + 12} air`)
  rcon.close()
  finish()
})
setTimeout(() => { check('finished in time', false); finish() }, 60000)
