// Bedrock boats against a creative-mode Flint with RCON on: a boat shows up as Bedrock
// expects it (raised 0.375, turned 90 degrees, with its wood, buoyancy and hull strength),
// tapping it seats the player (link, seat position, locked rotation), the stick rows it when
// the client leaves the boat to the server, a client that moves the boat itself is followed
// (and put back after a move the server refuses), leaving it unlinks the player, and a chest
// boat opens its chest by sneak-tap and by the inventory key while riding, keeping what a
// stack request puts in.
// usage: node bboat.js <bedrock port> <rcon port> [rcon password]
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

const name = 'BedBoat'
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
  const boatPos = async tag => nums(await rcon.cmd(`data get entity @e[tag=${tag},limit=1] Pos`))
  const boatYaw = async tag => nums(await rcon.cmd(`data get entity @e[tag=${tag},limit=1] Rotation`))[0]
  const moves = (id, i) => [...since('move_entity', i), ...since('move_entity_delta', i)].filter(p => BigInt(p.runtime_entity_id) === id)

  // ---- How a boat looks. ----
  await rcon.cmd(`summon oak_boat ${fx + 2.5} ${fy} ${fz + 0.5} {Tags:["bb"]}`)
  await rcon.cmd(`summon cherry_boat ${fx + 2.5} ${fy} ${fz + 6.5} {Tags:["cherry"],Rotation:[90f,0f]}`)
  await rcon.cmd(`summon bamboo_raft ${fx + 5.5} ${fy} ${fz + 6.5} {Tags:["raft"]}`)
  await sleep(800)
  const boats = adds('minecraft:boat')
  const oak = boats.find(p => Math.abs(p.position.z - (fz + 0.5)) < 0.01)
  const cherry = boats.find(p => Math.abs(p.position.x - (fx + 2.5)) < 0.01 && Math.abs(p.position.z - (fz + 6.5)) < 0.01)
  const raft = boats.find(p => Math.abs(p.position.x - (fx + 5.5)) < 0.01)
  check('boats and rafts appear as minecraft:boat', oak && cherry && raft, short(boats.map(p => p.position)))
  if (!oak || !cherry || !raft) return finish()
  const boat = BigInt(oak.runtime_id)
  check('raised 0.375 above where Java has it', Math.abs(oak.position.y - (fy + 0.375)) < 1e-4, short(oak.position))
  check('turned 90 degrees from the Java yaw', oak.yaw === 90 && cherry.yaw === 180, `${oak.yaw} ${cherry.yaw}`)
  check('the wood is the variant (oak 0, bamboo 7, cherry 8)', meta(oak, 'variant') === 0 && meta(raft, 'variant') === 7 && meta(cherry, 'variant') === 8, short([meta(oak, 'variant'), meta(raft, 'variant'), meta(cherry, 'variant')]))
  check('it floats (is_buoyant and buoyancy_data naming water)', meta(oak, 'is_buoyant') === 1 && String(meta(oak, 'buoyancy_data')).includes('minecraft:water'), short([meta(oak, 'is_buoyant'), meta(oak, 'buoyancy_data')]))
  check('a whole hull (health 40, no hurt time)', meta(oak, 'health') === 40 && meta(oak, 'hurt_time') === 0, short([meta(oak, 'health'), meta(oak, 'hurt_time')]))
  // Flags 64 and up come in flags_extended as bit (flag - 64), and minecraft-data's names for
  // them are one too early (its first list has 65 names): COLLIDABLE (121) reads as
  // wasd_air_controlled.
  const f = meta(oak, 'flags') || {}, f2 = meta(oak, 'flags_extended') || {}
  check('it can be stood on and is not silent', f2.wasd_air_controlled === true && f.has_collision === true && !f.silent, short({ collidable: f2.wasd_air_controlled, silent: f.silent, has_collision: f.has_collision }))

  // ---- Getting in. ----
  let nl = count('set_entity_link')
  tap(boat, 'interact'); await sleep(500)
  const link = links().slice(nl).find(l => BigInt(l.ridden_entity_id) === boat && BigInt(l.rider_entity_id) === me)
  check('tapping the boat seats the player (rider link)', link && link.type === 1, short(links().slice(nl)))
  const seat = lastData(me, 'rider_seat_position')
  // Alone in the boat the rider sits in the middle (Java's seat a third of the way up, as
  // Bedrock counts a player's seat, less the 0.3 Bedrock boats sit their riders lower).
  check('with a seat in the middle of the boat', seat && Math.abs(seat.z) < 1e-3 && Math.abs(seat.x) < 1e-3 && Math.abs(seat.y - 0.9075) < 1e-3, short(seat))
  check('and the rider turned and held to the boat', lastData(me, 'rider_rotation_locked') === 1 && lastData(me, 'rider_max_rotation') === 90, short([lastData(me, 'rider_rotation_locked'), lastData(me, 'rider_max_rotation'), lastData(me, 'rider_min_rotation'), lastData(me, 'rider_seat_rotation_offset')]))

  // ---- The stick rows a boat the server moves. ----
  let from = await boatPos('bb')
  let nm = count('move_entity') + count('move_entity_delta'), nmi = [count('move_entity'), count('move_entity_delta')]
  let nd = datas(boat).length
  st.move = { x: 0, z: 1 }
  await sleep(2000)
  st.move = { x: 0, z: 0 }
  let to = await boatPos('bb')
  check('pushing the stick forward rows the boat ahead', to[2] - from[2] > 0.3 && Math.abs(to[0] - from[0]) < 1e-3, short([from, to]))
  const seen = [...since('move_entity', nmi[0]), ...since('move_entity_delta', nmi[1])].filter(p => BigInt(p.runtime_entity_id) === boat)
  check('and the client is shown it moving', seen.length > 5, `${seen.length} of ${count('move_entity') + count('move_entity_delta') - nm}`)
  const rowed = datas(boat).slice(nd).flatMap(p => p.metadata).filter(m => m.key === 'paddle_time_left' || m.key === 'paddle_time_right')
  check('with both paddles swinging (paddle times rising)', rowed.some(m => m.key === 'paddle_time_left' && m.value > 0.1) && rowed.some(m => m.key === 'paddle_time_right' && m.value > 0.1), short(rowed.slice(-4)))
  await sleep(600)
  const rest = [lastData(boat, 'paddle_time_left'), lastData(boat, 'paddle_time_right')]
  check('and at rest when the stick is let go', rest[0] === 0 && rest[1] === 0, short(rest))
  // Turning: the stick to the left turns the bow left (yaw falls).
  const yaw0 = await boatYaw('bb')
  st.move = { x: 1, z: 0 }
  await sleep(600)
  st.move = { x: 0, z: 0 }
  await sleep(1500)
  const yaw1 = await boatYaw('bb')
  check('the stick to the left turns it left', yaw1 < yaw0 - 3, `${yaw0} -> ${yaw1}`)

  // ---- A client that moves the boat itself. ----
  from = await boatPos('bb')
  st.flags = ['client_predicted_vehicle', 'up']
  st.predicted = oak.unique_id
  for (let i = 1; i <= 20; i++) {
    st.vehicleRot = { x: 0, z: 0 }
    st.pos = { x: from[0] + 0.1 * i, y: from[1] + 0.375, z: from[2] }
    await sleep(50)
  }
  await sleep(300)
  to = await boatPos('bb')
  check('is followed step by step', Math.abs(to[0] - (from[0] + 2)) < 1e-4 && Math.abs(to[1] - from[1]) < 1e-4 && Math.abs(to[2] - from[2]) < 1e-4, short([from, to]))
  check('with the Java yaw 90 less than the Bedrock one', await boatYaw('bb') === -90, `${await boatYaw('bb')}`)
  const mi = count('move_entity')
  st.pos = { x: to[0] + 40, y: to[1] + 0.375, z: to[2] }
  await sleep(300)
  const back = since('move_entity', mi).filter(p => BigInt(p.runtime_entity_id) === boat)
  const after = await boatPos('bb')
  check('a jump across the map is refused and the boat sent back', back.length >= 1 && Math.abs(back[0].position.x - to[0]) < 1e-3 && Math.abs(back[0].position.y - (to[1] + 0.375)) < 1e-3 && Math.abs(after[0] - to[0]) < 1e-4, short([back.map(p => p.position), after]))
  st.pos = { x: to[0], y: to[1] + 0.375, z: to[2] }
  st.flags = []; st.predicted = undefined; st.vehicleRot = undefined
  await sleep(200)

  // ---- Getting out. ----
  nl = count('set_entity_link')
  const np = count('move_player')
  c.queue('interact', { action_id: 'leave_vehicle', target_entity_id: boat, has_position: false })
  await sleep(500)
  const off = links().slice(nl).find(l => BigInt(l.ridden_entity_id) === boat && BigInt(l.rider_entity_id) === me)
  check('leaving the boat removes the link', off && off.type === 0, short(links().slice(nl)))
  const put = since('move_player', np).filter(p => BigInt(p.runtime_id) === me).pop()
  check('and sets the player down beside it', put && Math.hypot(put.position.x - to[0], put.position.z - to[2]) > 0.9 && Math.abs(put.position.y - 1.62 - fy) < 0.01, short(put && put.position))
  if (put) st.pos = { ...put.position }
  await sleep(200)

  // ---- A chest boat. ----
  await rcon.cmd(`tp ${name} ${fx + 0.5} ${fy} ${fz + 10.5}`)
  await sleep(400)
  st.pos = { x: fx + 0.5, y: fy + 1.62, z: fz + 10.5 }
  await rcon.cmd(`summon oak_chest_boat ${fx + 2.5} ${fy} ${fz + 10.5} {Tags:["cb"]}`)
  await sleep(600)
  const cbAdd = adds('minecraft:chest_boat')[0]
  check('a chest boat appears as minecraft:chest_boat', cbAdd, short((got.add_entity || []).map(p => p.entity_type)))
  if (!cbAdd) return finish()
  const cb = BigInt(cbAdd.runtime_id)
  check('with a chest of 27 slots (container type 34)', meta(cbAdd, 'container_type') === 34 && meta(cbAdd, 'container_base_size') === 27, short([meta(cbAdd, 'container_type'), meta(cbAdd, 'container_base_size')]))
  let no = count('container_open'), ni = count('inventory_content')
  st.flags = ['sneaking']
  await sleep(200)
  tap(cb, 'interact'); await sleep(500)
  st.flags = []
  let o = since('container_open', no)[0]
  check('a sneak-tap opens the chest as an entity container', o && BigInt(o.runtime_entity_id) === cb && (o.window_type === 'chest_boat' || o.window_type === 34), short(o))
  if (!o) return finish()
  let content = since('inventory_content', ni).find(p => p.window_id === o.window_id)
  check('with its 27 slots', content && content.input.length === 27, short(content && content.input.length))
  const reg = got.item_registry && got.item_registry[0]
  const ids = {}
  for (const e of (reg && reg.itemstates) || []) ids[e.name] = e.runtime_id
  const dirt = got.creative_content[0].items.find(x => x.item.network_id === ids['minecraft:dirt'])
  let r = await request([{ type_id: 'craft_creative', legacy_type_id: 12, item_id: dirt.entry_id, times_crafted: 1 },
    { type_id: 'take', legacy_type_id: 0, count: 5, source: slot('creative_output', 50, 0), destination: slot('hotbar', 1, 0) }])
  const inHand = slotOf(r, 'hotbar', 1)
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 5, source: slot('hotbar', 1, inHand && inHand.item_stack_id), destination: slot('container', 3, 0) }])
  check('5 dirt go into the chest', r && r.status === 'ok' && slotOf(r, 'container', 3) && slotOf(r, 'container', 3).count === 5, short(r))
  const saved = await rcon.cmd('data get entity @e[tag=cb,limit=1] Items')
  check('and are in the boat on the server', saved.includes('minecraft:dirt') && saved.includes('Slot: 3b') && /count: 5\b/.test(saved), saved)
  c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false }); await sleep(300)
  nl = count('set_entity_link')
  tap(cb, 'interact'); await sleep(500)
  check('a plain tap gets in', links().slice(nl).some(l => BigInt(l.ridden_entity_id) === cb && BigInt(l.rider_entity_id) === me && l.type === 1), short(links().slice(nl)))
  no = count('container_open'); ni = count('inventory_content')
  c.queue('interact', { action_id: 'open_inventory', target_entity_id: me, has_position: false })
  await sleep(500)
  o = since('container_open', no)[0]
  content = o && since('inventory_content', ni).find(p => p.window_id === o.window_id)
  check('the inventory key opens the chest while riding', o && BigInt(o.runtime_entity_id) === cb && content && content.input[3] && content.input[3].network_id === ids['minecraft:dirt'] && content.input[3].count === 5, short([o, content && content.input[3]]))
  if (o) { c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false }); await sleep(300) }
  c.queue('interact', { action_id: 'leave_vehicle', target_entity_id: cb, has_position: false })
  await sleep(400)
  // A creative hit takes the boat away.
  const nr = count('remove_entity')
  tap(cb, 'attack'); await sleep(500)
  check('a creative hit removes the boat', since('remove_entity', nr).some(p => BigInt(p.entity_id_self) === cb), short(since('remove_entity', nr)))
  await rcon.cmd('kill @e[type=!player]')
  rcon.close()
  finish()
})
setTimeout(() => { check('finished in time', false); finish() }, 60000)
