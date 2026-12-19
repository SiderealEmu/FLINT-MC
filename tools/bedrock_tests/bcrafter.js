// Bedrock crafter check against a creative-mode Flint: a placed crafter sends its Crafter
// block actor, opens as a crafter window, takes planks into its grid through the crafter
// container and previews the crafting table in slot 50, switches an empty slot off with
// toggle_crafter_slot_request (the block actor's disabled_slots mask follows), refuses an
// item in a switched-off slot and refuses to switch off a filled one, then switches the
// slot on again.
// usage: node bcrafter.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Craftr', raknetBackend: 'jsp-raknet', version: '1.26.70' })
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
  const by = Math.round(sg.y - 1.62)
  const cx = Math.floor(sg.x) + 3, cz = Math.floor(sg.z)
  const use = (x, y, z) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  const actors = n => since('block_entity_data', n).map(p => short(p.nbt).replace(/\s/g, '')).filter(t => t.includes('Crafter'))
  const mask = t => { const m = t && /"disabled_slots":\{"type":"short","value":(-?\d+)\}/.exec(t); return m ? +m[1] : null }
  const toggle = (s, disabled) => c.queue('toggle_crafter_slot_request', { position: { x: cx, y: by, z: cz }, slot: s, disabled })

  await pick('minecraft:crafter', 1, 0)
  const be0 = count('block_entity_data')
  use(cx, by - 1, cz); await sleep(500)
  const placed = actors(be0)
  check('a placed crafter sends its Crafter block actor (no slots off)', placed.length && mask(placed[placed.length - 1]) === 0, short(placed))

  await pick('minecraft:oak_planks', 4, 1)
  await pick('minecraft:dirt', 1, 2)
  const o0 = count('container_open')
  use(cx, by, cz); await sleep(400)
  const o = since('container_open', o0).find(p => p.window_type === 'crafter')
  check('the crafter opens a crafter window', o, short(since('container_open', o0)))
  if (!o) return finish()
  const win = String(o.window_id)

  const s0 = count('inventory_slot')
  let good = true
  for (const s of [0, 1, 3, 4]) {
    const r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 1, (hot[1] || [0])[0]), destination: slot('crafter', s, 0) }])
    const d = slotOf(r, 'crafter', s)
    if (!(ok(r) && d && d.count === 1)) { good = false; check(`a plank goes into crafter slot ${s}`, false, short(r)) }
  }
  check('four planks go into the grid through the crafter container', good)
  await sleep(300)
  const prev = since('inventory_slot', s0).filter(p => String(p.window_id) === win && p.slot === 50)
  const last = prev[prev.length - 1]
  check('slot 50 previews the crafting table', last && last.item.network_id === ids['minecraft:crafting_table'], short(prev))

  let a0 = count('block_entity_data')
  toggle(2, true); await sleep(400)
  let t = actors(a0)
  check('toggle_crafter_slot_request switches empty slot 2 off (mask 4)', t.length && mask(t[t.length - 1]) === 4, short(t))
  a0 = count('block_entity_data')
  toggle(0, true); await sleep(400)
  t = actors(a0)
  check('a slot holding a plank stays on', t.every(x => mask(x) === 4), short(t))
  let r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 2, (hot[2] || [0])[0]), destination: slot('crafter', 2, 0) }])
  check('a switched-off slot refuses an item', r && r.status !== 'ok', short(r))
  a0 = count('block_entity_data')
  toggle(2, false); await sleep(400)
  t = actors(a0)
  check('and switches on again (mask 0)', t.length && mask(t[t.length - 1]) === 0, short(t))
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 2, (hot[2] || [0])[0]), destination: slot('crafter', 2, 0) }])
  check('then takes the dirt', ok(r), short(r))
  c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false })
  await sleep(300)
  finish()
})
