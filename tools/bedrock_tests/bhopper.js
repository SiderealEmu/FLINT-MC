// Bedrock hopper check against a creative-mode Flint: a hopper placed (sneaking) on top of a
// chest faces down into it; items put into the hopper leave one at a time, the open hopper
// screen showing each change, and end up in the chest.
// usage: node bhopper.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Hopper', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })

let reqId = -1
const responses = () => (got.item_stack_response || []).flatMap(p => p.responses)
async function request(actions) {
  const id = reqId; reqId -= 2
  c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
  for (let i = 0; i < 40; i++) {
    const r = responses().find(r => r.request_id === id)
    if (r) return r
    await sleep(25)
  }
  return null
}
function slotOf(r, container, index) {
  const g = r && r.containers && r.containers.find(g => g.slot_type.container_id === container)
  return g && g.slots.find(s => s.slot === index)
}
const since = (name, n) => (got[name] || []).slice(n)
const count = name => (got[name] || []).length

let tick = 0n
function input(pos, sneaking) {
  c.queue('player_auth_input', {
    pitch: 60, yaw: 0, position: pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: sneaking ? ['vertical_collision', 'sneaking'] : ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 60, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: -1, z: 0 }, raw_move_vector: { x: 0, z: 0 },
  })
}

c.once('spawn', async () => {
  await sleep(1500)
  const reg = got.item_registry && got.item_registry[0]
  const ids = {}
  for (const e of (reg && reg.itemstates) || []) ids[e.name] = e.runtime_id
  const creative = got.creative_content[0].items
  const pick = async (name, n, hotbar) => {
    const e = creative.find(x => x.item.network_id === ids[name])
    if (!e) { check(`${name} in the creative inventory`, false); return 0 }
    const r = await request([{ type_id: 'craft_creative', legacy_type_id: 12, item_id: e.entry_id, times_crafted: 1 },
      { type_id: 'take', legacy_type_id: 0, count: n, source: slot('creative_output', 50, 0), destination: slot('hotbar', hotbar, 0) }])
    const s = slotOf(r, 'hotbar', hotbar)
    return s ? s.item_stack_id : 0
  }
  const sg = got.start_game[0].player_position
  const bx = Math.floor(sg.x), by = Math.round(sg.y - 1.62), bz = Math.floor(sg.z) + 2
  const use = (x, y, z) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  let held = 0
  const place = async (name, x, y) => {
    if (held) await request([{ type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('hotbar', 0, held) }])
    held = await pick(name, 1, 0)
    use(x, y - 1, bz); await sleep(300)
  }
  const open = async (x, y, type) => {
    const n = count('container_open')
    use(x, y, bz); await sleep(400)
    return since('container_open', n).find(p => p.window_type === type && p.coordinates.x === x && p.coordinates.y === y)
  }
  const close = async (o) => { c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false }); await sleep(300) }

  await place('minecraft:chest', bx, by)
  const pos = { x: sg.x, y: sg.y, z: sg.z }
  input(pos, true); await sleep(200)
  await place('minecraft:hopper', bx, by + 1)
  input(pos, false); await sleep(200)
  let o = await open(bx, by + 1, 'hopper')
  check('the hopper on the chest opened (sneaking placed it instead of opening the chest)', o, short(since('container_open', 0).slice(-2)))
  if (!o) return finish()
  const dirt = await pick('minecraft:dirt', 4, 1)
  const slots = count('inventory_slot')
  const r = await request([{ type_id: 'place', legacy_type_id: 1, count: 4, source: slot('hotbar', 1, dirt), destination: slot('container', 0, 0) }])
  check('4 dirt placed into the hopper', r && r.status === 'ok' && slotOf(r, 'container', 0) && slotOf(r, 'container', 0).count === 4, short(r))
  await sleep(2200)
  const upd = since('inventory_slot', slots).filter(p => p.window_id === o.window_id && p.slot === 0)
  const counts = upd.map(p => p.item.network_id ? p.item.count : 0)
  check('the open hopper showed it emptying one item at a time', counts.join(',') === '3,2,1,0', short(counts))
  await close(o)
  const inv = count('inventory_content')
  o = await open(bx, by, 'container')
  const content = o && since('inventory_content', inv).find(p => p.window_id === o.window_id)
  const first = content && content.input[0]
  check('the chest below holds the 4 dirt', first && first.network_id === ids['minecraft:dirt'] && first.count === 4, short(first))
  if (o) await close(o)
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('TIMEOUT'); finish() }, 30000)
