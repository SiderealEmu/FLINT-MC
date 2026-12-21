// Bedrock players riding to other dimensions, against a creative-mode Flint with RCON on: a
// minecart and a boat take their player through an end portal and a nether portal. The client
// gets ChangeDimension, then the vehicle again under a new id with a rider link, a seat, and
// can steer the boat over there; the portal is heard; and /tp with ~ moves the player.
// usage: node btravel.js <bedrock port> <rcon port> [rcon password]
const bedrock = require('bedrock-protocol')
const net = require('net')
const port = +process.argv[2], rconPort = +process.argv[3], rconPass = process.argv[4] || 'parity'
const EYE = 1.62, name = 'BedTravel'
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
  return { login: () => send(3, rconPass), cmd: t => send(2, t) }
}
const nums = t => (String(t).split('entity data: ')[1] || '').match(/-?\d+(\.\d+)?([eE][-+]?\d+)?/g)?.map(Number) || []

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const log = []   // [packet name, params] in order
let me = null
const st = { pos: null, flags: [], vehicleRot: undefined, predicted: undefined }
c.on('packet', d => {
  const n = d.data.name, p = d.data.params
  log.push([n, p])
  if (n === 'change_dimension') {
    st.pos = { ...p.position }
    st.flags = []; st.predicted = undefined; st.vehicleRot = undefined
    if (p.loading_screen_id !== undefined) setTimeout(() => c.queue('serverbound_loading_screen', { type: 2, loading_screen_id: p.loading_screen_id }), 200)
  }
  if (n === 'move_player' && me !== null && BigInt(p.runtime_id) === me) st.pos = { ...p.position }
})
c.on('error', e => results.push(['no decode errors', false, e && e.message]))
let closed = false
c.on('close', () => { closed = true })

let tick = 0n
function input() {
  if (!st.pos) return
  const still = { x: 0, z: 0 }
  c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: st.pos, move_vector: still, head_yaw: 0,
    input_data: ['vertical_collision', ...st.flags], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: still, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: st.vehicleRot, predicted_vehicle: st.predicted,
    analogue_move_vector: still, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: still,
  })
}

function finish() {
  let ok = true
  for (const [n, pass, v] of results) { console.log((pass ? 'PASS ' : 'FAIL ') + n + (pass || v === '' ? '' : ' :: ' + v)); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}
setTimeout(() => { check('done in time', false); finish() }, 80000)

c.once('spawn', async () => {
  const sg = log.find(l => l[0] === 'start_game')[1]
  me = BigInt(sg.runtime_entity_id)
  c.queue('set_local_player_as_initialized', { runtime_entity_id: sg.runtime_entity_id })
  st.pos = { ...sg.player_position }
  setInterval(input, 50)
  const rcon = rconClient()
  await rcon.login()
  const run = async (...cmds) => { for (const x of cmds) await rcon.cmd(x) }
  const dim = async () => String(await rcon.cmd(`data get entity ${name} Dimension`)).split('entity data: ')[1]
  const cart = async () => nums(await rcon.cmd('data get entity @e[tag=bt,limit=1] Pos'))
  const home = async () => {
    await run(`ride ${name} dismount`, 'kill @e[tag=bt]', `execute in overworld run tp ${name} 8200.5 -60 36.5 0 0`)
    await sleep(1500)
    await run('kill @e[tag=bt]')
    await sleep(300)
  }
  await sleep(800)
  await run(`gamemode creative ${name}`, 'execute in overworld run forceload add 8180 16 8227 63', 'execute in the_nether run forceload add 1008 -16 1039 31')
  await home()
  await run('execute in overworld run fill 8190 -60 30 8215 -54 50 air', 'execute in overworld run fill 8190 -61 30 8215 -61 50 grass_block')
  await sleep(1500)

  // What a trip must have brought: the vehicle under a new id, and a rider link to it.
  const arrived = (from, kind) => {
    const l = log.slice(from), i = l.findIndex(x => x[0] === 'change_dimension')
    const after = i < 0 ? [] : l.slice(i)
    const add = after.filter(x => x[0] === 'add_entity' && x[1].entity_type === kind).pop()
    const links = after.filter(x => x[0] === 'set_entity_link').map(x => x[1].link)
    const adds = add ? add[1].links || [] : []
    const link = add && [...links, ...adds].find(k => BigInt(k.ridden_entity_id) === BigInt(add[1].runtime_id) && BigInt(k.rider_entity_id) === me && k.type !== 0 && k.type !== 'remove')
    const seat = after.filter(x => x[0] === 'set_entity_data' && BigInt(x[1].runtime_entity_id) === me).flatMap(x => x[1].metadata).filter(m => m.key === 'rider_seat_position').pop()
    const sound = after.some(x => x[0] === 'level_sound_event' && x[1].sound_id === 'portal.travel')
    return { change: i < 0 ? null : l[i][1], add: add && add[1], link, seat: seat && seat.value, sound, l: after.map(x => x[0]) }
  }

  // ---- A minecart through an end portal. ----
  await run('execute in overworld run summon minecart 8200.5 -60 40.5 {Tags:["bt"]}', `ride ${name} mount @e[tag=bt,limit=1]`)
  await sleep(500)
  let from = log.length
  await run('execute in overworld run setblock 8200 -60 40 end_portal')
  await sleep(2500)
  let a = arrived(from, 'minecraft:minecart')
  check('in a minecart into an end portal: ChangeDimension to the End', a.change && a.change.dimension === 2 && await dim() === '"minecraft:the_end"', short([a.change, await dim()]))
  check('with the minecart there too', a.add && Math.abs(a.add.position.x - 100.5) < 0.1 && Math.abs(a.add.position.z - 0.5) < 0.1, short(a.add && a.add.position))
  check('and the player linked to it', a.link, short(a.l.filter(n => !/chunk|biome/.test(n)).slice(0, 60)))
  check('on its seat', a.seat, short(a.seat))
  check('having heard the portal', a.sound)
  await run('execute in overworld run setblock 8200 -60 40 air')
  await home()

  // ---- Steering a boat into a nether portal. ----
  await run('execute in overworld run fill 8199 -61 42 8202 -57 42 obsidian', 'execute in overworld run fill 8200 -60 42 8201 -58 42 nether_portal[axis=x]')
  await run('execute in overworld run summon oak_boat 8201.0 -60 40.5 {Tags:["bt"]}', `ride ${name} mount @e[tag=bt,limit=1]`)
  await sleep(500)
  const boat = log.filter(l => l[0] === 'add_entity' && l[1].entity_type === 'minecraft:boat').pop()
  from = log.length
  const at = await cart()
  st.flags = ['client_predicted_vehicle', 'up']; st.predicted = boat[1].unique_id; st.vehicleRot = { x: 0, z: 90 }
  for (let i = 1; i <= 12 && st.predicted !== undefined; i++) {
    st.pos = { x: at[0], y: at[1] + 0.375, z: at[2] + 0.15 * i }
    await sleep(50)
  }
  await sleep(2500)
  a = arrived(from, 'minecraft:boat')
  check('a boat steered into a nether portal: ChangeDimension to the Nether', a.change && a.change.dimension === 1 && await dim() === '"minecraft:the_nether"', short([a.change, await dim()]))
  check('with the boat there too, the player linked and seated', a.add && a.link && a.seat, short([a.add && a.add.position, a.link, a.seat]))
  check('and the portal heard', a.sound)
  // Over there it steers on.
  if (a.add) {
    const p = await cart()
    st.flags = ['client_predicted_vehicle', 'up']; st.predicted = a.add.unique_id; st.vehicleRot = { x: 0, z: 90 }
    for (let i = 1; i <= 5; i++) { st.pos = { x: p[0], y: p[1] + 0.375, z: p[2] + 0.1 * i }; await sleep(60) }
    await sleep(300)
    const q = await cart()
    check('where the player steers it on', Math.abs(q[2] - p[2] - 0.5) < 0.02 && Math.abs(q[0] - p[0]) < 0.02, short([p, q]))
    st.flags = []; st.predicted = undefined; st.vehicleRot = undefined
  }
  await home()

  // ---- /tp and /rotate. ----
  from = log.length
  await run(`execute as ${name} at @s run tp @s ~1 ~ ~2`)
  await sleep(400)
  const mv = log.slice(from).filter(l => l[0] === 'move_player' && BigInt(l[1].runtime_id) === me).pop()
  check('/tp with ~ moves the player that far', mv && Math.abs(mv[1].position.x - 8201.5) < 0.01 && Math.abs(mv[1].position.y - (-60 + EYE)) < 0.01 && Math.abs(mv[1].position.z - 38.5) < 0.01, short(mv && mv[1].position))
  from = log.length
  await run(`rotate ${name} 45 10`)
  await sleep(400)
  const tv = log.slice(from).filter(l => l[0] === 'move_player' && BigInt(l[1].runtime_id) === me).pop()
  check('/rotate turns the player', tv && Math.abs(tv[1].yaw - 45) < 0.01 && Math.abs(tv[1].pitch - 10) < 0.01, short(tv && tv[1]))
  await run('execute in overworld run fill 8199 -61 42 8202 -57 42 air', 'execute in overworld run fill 8199 -61 42 8202 -61 42 grass_block')
  check('the client stayed connected', !closed)
  finish()
})
