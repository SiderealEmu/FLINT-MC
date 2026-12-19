// Bedrock beacon check against a creative-mode Flint: a level-1 beacon (3x3 of iron blocks)
// sends its Beacon block actor, opens as a beacon window, takes an emerald into
// beacon_payment, refuses an effect the pyramid is too small for (keeping the payment),
// accepts haste through the beacon_payment action followed by the client's destroy (the
// block actor then names the effect, and MobEffect haste arrives with the next pulse), and
// drops a payment left in the slot when the screen closes.
// usage: node bbeacon.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Beacon', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
const hot = {}
c.on('packet', d => {
  const name = d.data.name, p = d.data.params;
  (got[name] = got[name] || []).push(p)
  if (name === 'item_stack_response') {
    for (const r of p.responses) {
      if (r.status !== 'ok') continue
      for (const g of r.containers || []) {
        if (g.slot_type.container_id !== 'hotbar' && g.slot_type.container_id !== 'hotbar_and_inventory') continue
        for (const s of g.slots) if (s.slot < 9) hot[s.slot] = [s.item_stack_id || 0, s.count]
      }
    }
  } else if (name === 'inventory_slot' && p.window_id === 'inventory' && p.slot < 9) {
    hot[p.slot] = [p.item.stack_id || 0, p.item.network_id ? p.item.count : 0]
  } else if (name === 'inventory_content' && p.window_id === 'inventory') {
    p.input.slice(0, 9).forEach((it, i) => { hot[i] = [it.stack_id || 0, it.network_id ? it.count : 0] })
  }
})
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
const ok = r => r && r.status === 'ok'

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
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
    const h = hot[hotbar]
    if (h && h[1] > 0) await request([{ type_id: 'destroy', legacy_type_id: 4, count: h[1], source: slot('hotbar', hotbar, h[0]) }])
    const r = await request([{ type_id: 'craft_creative', legacy_type_id: 12, item_id: e.entry_id, times_crafted: 1 },
      { type_id: 'take', legacy_type_id: 0, count: n, source: slot('creative_output', 50, 0), destination: slot('hotbar', hotbar, 0) }])
    const s = slotOf(r, 'hotbar', hotbar)
    return s ? s.item_stack_id : 0
  }
  const sg = got.start_game[0].player_position
  const rid = BigInt(c.entityId || got.start_game[0].runtime_entity_id || 0)
  const by = Math.round(sg.y - 1.62)
  const cx = Math.floor(sg.x) + 3, cz = Math.floor(sg.z)
  const use = (x, y, z) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })

  // ---- build: 3x3 of iron blocks, the beacon on top ----
  await pick('minecraft:iron_block', 1, 0)
  for (let dx = -1; dx <= 1; dx++) for (let dz = -1; dz <= 1; dz++) { use(cx + dx, by - 1, cz + dz); await sleep(60) }
  await sleep(300)
  await pick('minecraft:beacon', 1, 0)
  const be0 = count('block_entity_data')
  use(cx, by, cz); await sleep(500)
  const actor = since('block_entity_data', be0).map(p => p.nbt).find(n => JSON.stringify(n).includes('Beacon'))
  check('a placed beacon sends its Beacon block actor', actor, short(since('block_entity_data', be0)))

  // The server counts the pyramid every four seconds.
  await sleep(4200)
  await pick('minecraft:emerald', 1, 1)
  await pick('minecraft:emerald', 1, 2)
  const o0 = count('container_open')
  use(cx, by + 1, cz); await sleep(400)
  const o = since('container_open', o0).find(p => p.window_type === 'beacon')
  check('the beacon opens a beacon window', o, short(since('container_open', o0)))
  if (!o) return finish()

  let r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 1, (hot[1] || [0])[0]), destination: slot('beacon_payment', 27, 0) }])
  let d = slotOf(r, 'beacon_payment', 27)
  check('an emerald goes into beacon_payment', ok(r) && d && d.count === 1, short(r))
  const pay = d ? d.item_stack_id : 0

  r = await request([{ type_id: 'beacon_payment', legacy_type_id: 10, primary_effect: 5, secondary_effect: 0 },
    { type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('beacon_payment', 27, pay) }])
  check('strength (needs level 3) is refused on a level-1 beacon', r && r.status !== 'ok', short(r))

  const m0 = count('mob_effect'), a0 = count('block_entity_data')
  r = await request([{ type_id: 'beacon_payment', legacy_type_id: 10, primary_effect: 3, secondary_effect: 0 },
    { type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('beacon_payment', 27, pay) }])
  d = slotOf(r, 'beacon_payment', 27)
  check('haste is accepted and the payment used up', ok(r) && d && d.count === 0, short(r))
  await sleep(300)
  const chosen = since('block_entity_data', a0).map(p => p.nbt).find(n => JSON.stringify(n).includes('Beacon'))
  const txt = short(chosen)
  check('the block actor now names haste (Bedrock id 3)', chosen && /"primary","value":3/.test(txt.replace(/\s/g, '')) || /"primary":\{"type":"int","value":3\}/.test(txt), txt)
  let e = null
  for (let i = 0; i < 50 && !e; i++) {
    await sleep(100)
    e = since('mob_effect', m0).find(p => BigInt(p.runtime_entity_id) === rid && p.effect_id === 3)
  }
  check('MobEffect haste I for 11 s arrives with the next pulse', e && e.amplifier === 0 && e.duration === 220, short(since('mob_effect', m0)))

  // A payment left in the slot drops when the screen closes.
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 2, (hot[2] || [0])[0]), destination: slot('beacon_payment', 27, 0) }])
  check('a second emerald goes in', ok(r), short(r))
  const i0 = count('add_item_entity')
  c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false })
  await sleep(500)
  const drop = since('add_item_entity', i0).find(p => p.item && p.item.network_id === ids['minecraft:emerald'])
  check('closing drops the payment as an item', drop, short(since('add_item_entity', i0)))
  finish()
})
