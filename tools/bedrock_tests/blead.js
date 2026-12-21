// Bedrock leads against a Flint with RCON on: a tap with a lead puts it on a mob, which the
// client sees as the leashed flag and the holder's id in the mob's actor data, and hears;
// the next tap takes it off (the remove-leash actor event) and the lead drops; a tap on a
// fence ties the mob to a knot, Bedrock's own leash knot actor in the middle of the fence
// block; a mob that is shown before its knot gets its data again once the knot is there;
// a tap on the knot takes the mob back; a lead snaps when the holder is too far; the knot
// goes with its fence.
// usage: node blead.js <bedrock port> <rcon port> [rcon password]
const bedrock = require('bedrock-protocol')
const net = require('net')
const port = +process.argv[2], rconPort = +process.argv[3], rconPass = process.argv[4] || 'parity'
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail === undefined ? '' : detail]) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 500) }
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

const name = 'BedLead'
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
const order = []
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params); order.push([d.data.name, d.data.params]) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })

const st = { pos: null }
let tick = 0n
function input() {
  c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: st.pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  })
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
  setInterval(input, 50)
  const rcon = rconClient()
  await rcon.login()
  await sleep(1200)
  const fx = Math.floor(sg.player_position.x), fy = Math.round(sg.player_position.y - 1.62), fz = Math.floor(sg.player_position.z)
  await rcon.cmd(`op ${name}`)
  await rcon.cmd(`gamemode survival ${name}`)
  await rcon.cmd('gamerule spawn_mobs false')
  await rcon.cmd('kill @e[type=!player]')
  await rcon.cmd(`fill ${fx - 4} ${fy} ${fz - 4} ${fx + 6} ${fy + 4} ${fz + 6} air`)
  await rcon.cmd(`fill ${fx - 4} ${fy - 1} ${fz - 4} ${fx + 6} ${fy - 1} ${fz + 6} stone`)
  await rcon.cmd(`tp ${name} ${fx + 0.5} ${fy} ${fz + 0.5}`)
  await rcon.cmd(`clear ${name}`)
  await sleep(600)
  st.pos = { x: fx + 0.5, y: fy + 1.62, z: fz + 0.5 }

  const meta = (p, key) => { const m = (p.metadata || []).find(m => m.key === key); return m && m.value }
  const count = n => (got[n] || []).length
  const since = (n, from) => (got[n] || []).slice(from)
  const datas = id => (got.set_entity_data || []).filter(p => BigInt(p.runtime_entity_id) === id)
  const lastData = (id, key) => { const m = datas(id).flatMap(p => p.metadata).filter(m => m.key === key); return m.length ? m[m.length - 1].value : undefined }
  const moves = id => (got.move_entity || []).filter(p => BigInt(p.runtime_entity_id) === id)
  const sounds = from => since('level_sound_event', from).map(p => [p.sound_id, p.entity_type])
  const heard = (from, sound) => sounds(from).some(s => s[0] === sound)
  const data = async (sel, path) => after(await rcon.cmd(`data get entity ${sel} ${path}`), 'entity data: ')
  const near = (a, b) => Math.abs(a - b) < 1e-3
  // Summon something; returns its add_entity packet.
  const summon = async (kind, x, z, nbt) => {
    const n = count('add_entity')
    await rcon.cmd(`summon ${kind} ${x} ${fy} ${z} ${nbt}`)
    await sleep(500)
    return since('add_entity', n).find(p => p.entity_type === 'minecraft:' + kind)
  }
  const id = p => p && BigInt(p.runtime_id)
  // A tap or a hit on an entity; Bedrock sends where on it in world coordinates.
  const use = (eid, action, at) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: eid, action_type: action, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: st.pos, click_pos: at || { x: 0, y: 0, z: 0 } } } })
  const clean = async () => { await rcon.cmd('kill @e[type=!player]'); await sleep(200); await rcon.cmd('kill @e[type=item]'); await rcon.cmd(`clear ${name}`); await sleep(300) }
  const tap = (x, y, z) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: st.pos, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  const me = BigInt(sg.runtime_entity_id)
  const holder = id => { const v = lastData(id, 'lead_holder_eid'); return v === undefined ? undefined : BigInt(v) }
  const leashed = id => { const f = lastData(id, 'flags'); return f && !!f.leashed }
  const events = (from, id) => since('entity_event', from).filter(q => BigInt(q.runtime_entity_id) === id).map(q => q.event_id)
  const hold = async item => { await rcon.cmd(`item replace entity ${name} weapon.mainhand with ${item}`); await sleep(300) }

  // ---- A lead goes on and comes off. ----
  const [sx, sz] = [fx + 3.5, fz + 0.5]
  let p = await summon('cow', sx, sz, '{NoAI:1b,Tags:["c1"]}')
  const cow = id(p)
  check('a cow without a lead says so', p && !meta(p, 'flags').leashed && BigInt(meta(p, 'lead_holder_eid')) === -1n, short(p && [meta(p, 'flags').leashed, meta(p, 'lead_holder_eid')]))
  await hold('lead 2')
  let n = count('level_sound_event')
  use(cow, 'interact', { x: sx, y: fy + 0.7, z: sz })
  await sleep(600)
  check('a tap with a lead puts it on: the cow is leashed to the player', leashed(cow) && holder(cow) === me, short([leashed(cow), holder(cow), me]))
  check('heard as a lead going on', heard(n, 'lead.leash'), short(sounds(n)))
  check('one lead is used', /count: 1/.test(await data(name, 'SelectedItem')), short(await data(name, 'SelectedItem')))
  n = count('level_sound_event')
  let ne = count('entity_event'), ni = count('add_item_entity')
  use(cow, 'interact', { x: sx, y: fy + 0.7, z: sz })
  await sleep(600)
  check('the next tap takes it off', !leashed(cow) && holder(cow) === -1n, short([leashed(cow), holder(cow)]))
  check('with the remove-leash event', events(ne, cow).some(e => e === 'remove_leash' || e === 63), short(since('entity_event', ne)))
  check('heard, and the lead drops', heard(n, 'lead.unleash') && since('add_item_entity', ni).length === 1, short([sounds(n), since('add_item_entity', ni).length]))
  await rcon.cmd('kill @e[type=item]')

  // ---- Onto a fence and back. ----
  const [kx, kz] = [fx + 1, fz + 2]
  await rcon.cmd(`setblock ${kx} ${fy} ${kz} oak_fence`)
  use(cow, 'interact', { x: sx, y: fy + 0.7, z: sz })
  await sleep(500)
  let na = count('add_entity')
  n = count('level_sound_event')
  tap(kx, fy, kz)
  await sleep(700)
  let k = since('add_entity', na).find(q => q.entity_type === 'minecraft:leash_knot')
  let knot = id(k)
  check('a tap on a fence makes a leash knot in the middle of the fence block', k && near(k.position.x, kx + 0.5) && near(k.position.y, fy + 0.25) && near(k.position.z, kz + 0.5), short(k && k.position))
  check('and the cow hangs on it', leashed(cow) && holder(cow) === knot, short([leashed(cow), holder(cow), knot]))
  check('heard as a lead going on', heard(n, 'lead.leash'), short(sounds(n)))
  use(knot, 'interact', { x: kx + 0.5, y: fy + 0.5, z: kz + 0.5 })
  await sleep(600)
  check('a tap on the knot takes the cow back, and the knot goes', holder(cow) === me && (got.remove_entity || []).some(q => BigInt(q.entity_id_self) === knot), short([holder(cow), since('remove_entity', 0).slice(-2)]))

  // ---- A lead snaps. ----
  ne = count('entity_event')
  n = count('level_sound_event')
  await rcon.cmd(`tp ${name} ${fx + 0.5} ${fy} ${fz + 20.5}`)
  await sleep(300)
  st.pos = { x: fx + 0.5, y: fy + 1.62, z: fz + 20.5 }
  await sleep(600)
  check('twenty blocks away the lead has snapped', !leashed(cow) && events(ne, cow).some(e => e === 'remove_leash' || e === 63), short([leashed(cow), since('entity_event', ne)]))
  check('heard breaking', heard(n, 'lead.break'), short(sounds(n)))
  await rcon.cmd(`tp ${name} ${fx + 0.5} ${fy} ${fz + 0.5}`)
  await sleep(300)
  st.pos = { x: fx + 0.5, y: fy + 1.62, z: fz + 0.5 }
  await sleep(400)
  await clean()

  // ---- A mob shown before its knot. ----
  const from = order.length
  await rcon.cmd(`summon cow ${fx + 2.5} ${fy} ${fz + 4.5} {NoAI:1b,Tags:["c2"],leash:[I;${kx},${fy},${kz}]}`)
  await sleep(700)
  const seq = order.slice(from)
  const ci = seq.findIndex(q => q[0] === 'add_entity' && q[1].entity_type === 'minecraft:cow')
  const ki = seq.findIndex(q => q[0] === 'add_entity' && q[1].entity_type === 'minecraft:leash_knot')
  const cow2 = ci >= 0 ? BigInt(seq[ci][1].runtime_id) : -1n, knot2 = ki >= 0 ? BigInt(seq[ki][1].runtime_id) : -2n
  const again = seq.findIndex((q, i) => i > ki && q[0] === 'set_entity_data' && BigInt(q[1].runtime_entity_id) === cow2 && q[1].metadata.some(m => m.key === 'lead_holder_eid' && BigInt(m.value) === knot2))
  check('a cow summoned with a lead to a fence comes with its knot', ci >= 0 && ki >= 0, short([ci, ki]))
  check('its data names the knot once the client has the knot', ki >= 0 && again > ki, short([ci, ki, again]))

  // ---- The knot goes with its fence. ----
  ne = count('entity_event')
  n = count('level_sound_event')
  await rcon.cmd(`setblock ${kx} ${fy} ${kz} air`)
  await sleep(5600)
  check('without its fence the knot is gone within a hundred ticks', (got.remove_entity || []).some(q => BigInt(q.entity_id_self) === knot2), short(since('remove_entity', 0).slice(-2)))
  check('and the cow is free', events(ne, cow2).some(e => e === 'remove_leash' || e === 63) && !leashed(cow2), short([since('entity_event', ne), leashed(cow2)]))
  check('heard coming off', heard(n, 'lead.unleash'), short(sounds(n)))
  await clean()
  rcon.close()
  finish()
})
setTimeout(() => { check('finished in time', false); finish() }, 60000)
