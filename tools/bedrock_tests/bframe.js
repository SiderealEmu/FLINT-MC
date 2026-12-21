// Bedrock item frames and paintings against a creative-mode Flint with RCON on: a frame is
// shown as Bedrock's frame block facing the right way with a block actor, its item and the
// item's turn arrive in that block actor, a tap on the block turns the item or puts the held
// one in, a punch on the block empties the frame and the next one takes it away (the block
// goes back to air), a frame in a chunk the client had not loaded appears with the chunk,
// and paintings are added by Bedrock's name for the picture at the middle of the picture.
// usage: node bframe.js <bedrock port> <rcon port> [rcon password]
const bedrock = require('bedrock-protocol')
const net = require('net')
const port = +process.argv[2], rconPort = +process.argv[3], rconPass = process.argv[4] || 'parity'
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail === undefined ? '' : detail]) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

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
const after = (t, mark) => String(t).split(mark)[1]
const nums = t => (after(t, 'entity data: ') || '').match(/-?\d+(\.\d+)?([eE][-+]?\d+)?/g)?.map(Number) || []

// The network id of a block state, as the client's palette has it: the FNV-1a hash of the
// state's name and properties written as little-endian NBT.
const states = require('minecraft-data/minecraft-data/data/bedrock/1.26.70/blockStates.json')
function hashOf(e) {
  const str = s => { const b = Buffer.from(s), n = Buffer.alloc(2); n.writeUInt16LE(b.length); return Buffer.concat([n, b]) }
  const parts = [Buffer.from([0x0a, 0, 0]), Buffer.from([8]), str('name'), str('minecraft:' + e.name), Buffer.from([0x0a]), str('states')]
  for (const k of Object.keys(e.states).sort()) {
    const { type, value } = e.states[k]
    if (type === 'string') parts.push(Buffer.from([8]), str(k), str(value))
    else if (type === 'byte') parts.push(Buffer.from([1]), str(k), Buffer.from([value]))
    else { const v = Buffer.alloc(4); v.writeInt32LE(value); parts.push(Buffer.from([3]), str(k), v) }
  }
  parts.push(Buffer.from([0, 0]))
  let h = 0x811c9dc5
  for (const b of Buffer.concat(parts)) { h ^= b; h = Math.imul(h, 0x01000193) >>> 0 }
  return h
}
const frameBlock = (name, facing, map) => hashOf(states.find(e => e.name === name && e.states.facing_direction.value === facing && !!e.states.item_frame_map_bit.value === !!map && !e.states.item_frame_photo_bit.value))
const air = hashOf(states.find(e => e.name === 'air'))

const name = 'BedFrame'
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
const order = []
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params); order.push([d.data.name, d.data.params]) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })

const st = { pos: null }
let tick = 0n
function input(extra) {
  c.queue('player_auth_input', Object.assign({
    pitch: 0, yaw: 0, position: st.pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision', ...(extra && extra.block_action ? ['block_action'] : [])], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  }, extra || {}))
}

function finish() {
  let ok = true
  for (const [n, pass, v] of results) { console.log((pass ? 'PASS ' : 'FAIL ') + n + (v === '' ? '' : ' ' + v)); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}

c.once('spawn', async () => {
  const sg = got.start_game[0]
  c.queue('set_local_player_as_initialized', { runtime_entity_id: sg.runtime_entity_id })
  st.pos = { ...sg.player_position }
  let busy = false
  setInterval(() => { if (!busy) input() }, 50)
  const rcon = rconClient()
  await rcon.login()
  await sleep(1200)
  const fx = Math.floor(sg.player_position.x), fy = Math.round(sg.player_position.y - 1.62), fz = Math.floor(sg.player_position.z)
  await rcon.cmd(`gamemode creative ${name}`)
  await rcon.cmd('kill @e[type=!player]')
  await rcon.cmd(`fill ${fx - 3} ${fy} ${fz - 3} ${fx + 6} ${fy + 4} ${fz + 6} air`)
  await rcon.cmd(`tp ${name} ${fx + 0.5} ${fy} ${fz + 0.5}`)
  await rcon.cmd(`fill ${fx + 3} ${fy} ${fz - 3} ${fx + 3} ${fy + 4} ${fz + 6} stone`)
  await sleep(500)
  st.pos = { x: fx + 0.5, y: fy + 1.62, z: fz + 0.5 }

  const blocks = (x, y, z) => (got.update_block || []).filter(p => p.position.x === x && p.position.y === y && p.position.z === z && p.layer === 0)
  const lastBlock = (x, y, z) => { const u = blocks(x, y, z).pop(); return u && u.block_runtime_id >>> 0 }
  const actors = (x, y, z) => (got.block_entity_data || []).filter(p => p.position.x === x && p.position.y === y && p.position.z === z).map(p => p.nbt.value)
  const lastActor = (x, y, z) => actors(x, y, z).pop()
  const val = t => t && t.value
  const tap = (x, y, z) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: 4, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: st.pos, click_pos: { x: 0.5, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  const punch = async (x, y, z) => {
    busy = true
    input({ block_action: [{ action: 'start_break', position: { x, y, z }, face: 4 }] })
    await sleep(100)
    input({ block_action: [{ action: 'abort_break', position: { x, y, z }, face: 4 }] })
    busy = false
    await sleep(400)
  }
  const data = async (sel, path) => after(await rcon.cmd(`data get entity ${sel} ${path}`), 'entity data: ')

  // ---- A frame on a wall, facing west. ----
  const [ax, ay, az] = [fx + 2, fy + 1, fz]
  await rcon.cmd(`summon item_frame ${ax} ${ay} ${az} {Facing:4b,Tags:["a"]}`)
  await sleep(600)
  check('a frame is shown as the frame block facing its way', lastBlock(ax, ay, az) === frameBlock('frame', 4), short([lastBlock(ax, ay, az), frameBlock('frame', 4)]))
  let actor = lastActor(ax, ay, az)
  check('with a block actor of its own, holding nothing', actor && val(actor.id) === 'ItemFrame' && val(actor.x) === ax && val(actor.y) === ay && val(actor.z) === az && actor.Item === undefined, short(actor))
  check('no entity is added for it', !(got.add_entity || []).some(p => /frame/.test(p.entity_type)), short((got.add_entity || []).map(p => p.entity_type)))

  // ---- Its item and the item's turn. ----
  await rcon.cmd(`data merge entity @e[tag=a,limit=1] {Item:{id:"minecraft:diamond",count:1},ItemRotation:2b}`)
  await sleep(600)
  actor = lastActor(ax, ay, az)
  check('the item and its turn arrive in the block actor', actor && actor.Item && val(actor.Item.value.Name) === 'minecraft:diamond' && val(actor.ItemRotation) === 90, short(actor))
  tap(ax, ay, az)
  await sleep(600)
  actor = lastActor(ax, ay, az)
  check('a tap on the block turns the item', (await data('@e[tag=a,limit=1]', 'ItemRotation')) === '3b' && actor && val(actor.ItemRotation) === 135, short([await data('@e[tag=a,limit=1]', 'ItemRotation'), actor && val(actor.ItemRotation)]))

  // ---- Punches: the item goes, then the frame. ----
  await punch(ax, ay, az)
  actor = lastActor(ax, ay, az)
  check('a punch on the block empties the frame', (await data('@e[tag=a,limit=1]', 'Facing')) === '4b' && (await data('@e[tag=a,limit=1]', 'Item.id')) === undefined && actor && actor.Item === undefined, short(actor))
  check('and the frame block is still shown', lastBlock(ax, ay, az) === frameBlock('frame', 4), short(lastBlock(ax, ay, az)))
  await punch(ax, ay, az)
  check('the next punch takes the frame away, and the block is air again', (await data('@e[tag=a,limit=1]', 'Facing')) === undefined && lastBlock(ax, ay, az) === air, short([lastBlock(ax, ay, az), air]))

  // ---- Putting the held item in. ----
  await rcon.cmd(`summon glow_item_frame ${ax} ${ay} ${az + 2} {Facing:4b,Tags:["b"]}`)
  await rcon.cmd(`item replace entity ${name} weapon.mainhand with stick 3`)
  await sleep(600)
  check('a glowing frame is the glow frame block', lastBlock(ax, ay, az + 2) === frameBlock('glow_frame', 4) && val((lastActor(ax, ay, az + 2) || {}).id) === 'GlowItemFrame', short([lastBlock(ax, ay, az + 2), lastActor(ax, ay, az + 2)]))
  tap(ax, ay, az + 2)
  await sleep(600)
  actor = lastActor(ax, ay, az + 2)
  check('a tap with an item in hand puts it in', /minecraft:stick/.test(await data('@e[tag=b,limit=1]', 'Item.id')) && actor && actor.Item && val(actor.Item.value.Name) === 'minecraft:stick', short(actor))
  await rcon.cmd(`item replace entity ${name} weapon.mainhand with air`)

  // ---- Floors and ceilings. ----
  await rcon.cmd(`summon item_frame ${fx + 1} ${fy} ${fz + 3} {Facing:1b,Tags:["c"]}`)
  await sleep(500)
  check('a frame on the floor faces up', lastBlock(fx + 1, fy, fz + 3) === frameBlock('frame', 1), short(lastBlock(fx + 1, fy, fz + 3)))

  // ---- The world's block changing under a frame. ----
  await rcon.cmd(`setblock ${fx + 1} ${fy} ${fz + 3} stone`)
  await rcon.cmd(`setblock ${fx + 1} ${fy} ${fz + 3} air`)
  await sleep(500)
  const seen = blocks(fx + 1, fy, fz + 3).map(p => p.block_runtime_id >>> 0)
  check('a block update to air where a frame is shows the frame again', seen.length >= 4 && seen[seen.length - 2] === air && seen[seen.length - 1] === frameBlock('frame', 1), short(seen))

  // ---- A map covers the frame's face. ----
  await rcon.cmd(`summon item_frame ${ax} ${ay + 2} ${az} {Facing:4b,Item:{id:"minecraft:filled_map",count:1,components:{"minecraft:map_id":7}}}`)
  await sleep(600)
  actor = lastActor(ax, ay + 2, az)
  const tag = actor && actor.Item && actor.Item.value.tag && actor.Item.value.tag.value
  check('a frame holding a map is the frame block with its map face', lastBlock(ax, ay + 2, az) === frameBlock('frame', 4, true), short([lastBlock(ax, ay + 2, az), frameBlock('frame', 4, true)]))
  check('and its item names the map', actor && actor.Item && val(actor.Item.value.Name) === 'minecraft:filled_map' && tag && String(val(tag.map_uuid)) === '7', short(actor && actor.Item))

  // ---- Paintings. ----
  await rcon.cmd(`summon painting ${ax} ${ay} ${az - 2} {facing:1b,variant:"minecraft:skull_and_roses",Tags:["p"]}`)
  await sleep(600)
  const pos = nums(await rcon.cmd('data get entity @e[tag=p,limit=1] Pos'))
  const pic = (got.add_painting || []).pop()
  check('a painting is added by Bedrock\'s name for the picture', pic && pic.title === 'SkullAndRoses' && pic.direction === 1, short(pic))
  check('at the middle of the picture, where Java has it', pic && pos.length === 3 && Math.abs(pic.coordinates.x - pos[0]) < 1e-4 && Math.abs(pic.coordinates.y - pos[1]) < 1e-4 && Math.abs(pic.coordinates.z - pos[2]) < 1e-4, short([pic && pic.coordinates, pos]))
  await rcon.cmd('kill @e[tag=p]')
  await sleep(500)
  const pid = pic && BigInt(pic.runtime_entity_id)
  check('and removed like any entity', (got.remove_entity || []).some(p => BigInt(p.entity_id_self) === pid), short(got.remove_entity))

  // ---- A frame in a chunk the client has not loaded yet comes with the chunk. ----
  const [qx, qz] = [fx + 400, fz]
  await rcon.cmd(`forceload add ${qx - 16} ${qz - 16} ${qx + 16} ${qz + 16}`)
  await sleep(1500)
  await rcon.cmd(`setblock ${qx + 1} ${fy + 1} ${qz} stone`)
  await rcon.cmd(`summon item_frame ${qx} ${fy + 1} ${qz} {Facing:4b,Item:{id:"minecraft:diamond",count:1}}`)
  const mark = order.length
  await rcon.cmd(`tp ${name} ${qx - 2.5} ${fy} ${qz + 0.5}`)
  st.pos = { x: qx - 2.5, y: fy + 1.62, z: qz + 0.5 }
  // The far chunk can take a few seconds on a busy machine: wait for the frame, up to 8 s.
  for (let i = 0; i < 16; i++) {
    await sleep(500)
    if (i >= 5 && order.slice(mark).some(([n, p]) => n === 'update_block' && p.position.x === qx && p.position.y === fy + 1 && p.position.z === qz)) break
  }
  const later = order.slice(mark)
  const chunkAt = later.findIndex(([n, p]) => n === 'level_chunk' && p.x === (qx >> 4) && p.z === (qz >> 4))
  const frameAt = later.map(([n, p], i) => n === 'update_block' && p.position.x === qx && p.position.y === fy + 1 && p.position.z === qz && p.block_runtime_id >>> 0 === frameBlock('frame', 4) ? i : -1).filter(i => i >= 0).pop()
  check('a frame far away appears once its chunk has been sent', chunkAt >= 0 && frameAt !== undefined && frameAt > chunkAt, short([chunkAt, frameAt]))
  actor = lastActor(qx, fy + 1, qz)
  check('with its item', actor && actor.Item && val(actor.Item.value.Name) === 'minecraft:diamond', short(actor))
  await rcon.cmd(`forceload remove ${qx - 16} ${qz - 16} ${qx + 16} ${qz + 16}`)
  await rcon.cmd('kill @e[type=item_frame]'); await rcon.cmd('kill @e[type=glow_item_frame]')
  rcon.close()
  finish()
})
setTimeout(() => { check('finished in time', false); finish() }, 60000)
