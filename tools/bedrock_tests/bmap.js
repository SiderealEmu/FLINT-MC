// Bedrock map check against a creative-mode Flint: CraftingData turns on the cartography
// table's built-in recipes; using an empty map gives a filled map whose item NBT names it
// (map_uuid) and the server sends that map's clientbound_map_item_data (terrain pixels and
// the player's marker once held); map_info_request gets it again; the cartography table opens
// as a cartography window, takes a map and a glass pane, and its optional craft hands out a
// new, locked map; an empty map copies one (two of the same map_uuid); a map alone (a Bedrock
// rename, which Java has no counterpart for) makes nothing.
// usage: node bmap.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Mapper', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
const hot = {}     // hotbar slot -> [stack id, count, network id, map uuid]
function uuidOf(item) {
  const m = item && item.extra && /"map_uuid":\{"type":"long","value":\[(-?\d+),(-?\d+)\]\}/.exec(short(item.extra.nbt).replace(/\s/g, ''))
  return m ? (BigInt(m[1]) << 32n) + (BigInt(m[2]) & 0xffffffffn) : null
}
c.on('packet', d => {
  const name = d.data.name, p = d.data.params;
  (got[name] = got[name] || []).push(p)
  if (name === 'item_stack_response') {
    for (const r of p.responses) {
      if (r.status !== 'ok') continue
      for (const g of r.containers || []) {
        if (g.slot_type.container_id !== 'hotbar' && g.slot_type.container_id !== 'hotbar_and_inventory') continue
        for (const s of g.slots) if (s.slot < 9) hot[s.slot] = [s.item_stack_id || 0, s.count, (hot[s.slot] || [])[2], (hot[s.slot] || [])[3]]
      }
    }
  } else if (name === 'inventory_slot' && p.window_id === 'inventory' && p.slot < 9) {
    hot[p.slot] = [p.item.stack_id || 0, p.item.network_id ? p.item.count : 0, p.item.network_id, uuidOf(p.item)]
  } else if (name === 'inventory_content' && p.window_id === 'inventory') {
    p.input.slice(0, 9).forEach((it, i) => { hot[i] = [it.stack_id || 0, it.network_id ? it.count : 0, it.network_id, uuidOf(it)] })
  }
})
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })

let reqId = -1
const responses = () => (got.item_stack_response || []).flatMap(p => p.responses)
async function request(actions, names) {
  const id = reqId; reqId -= 2
  c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: names || [], cause: 'chat_public' }] })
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
  const cd = got.crafting_data[0]
  const multi = (cd && cd.multi_recipes) || []
  check('CraftingData turns on the four built-in map recipes', multi.length === 4 && multi.every(m => m.network_id > 0), short(multi))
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
  const rid = BigInt(got.start_game[0].runtime_entity_id)
  const sg = got.start_game[0].player_position
  const by = Math.round(sg.y - 1.62)
  const tx = Math.floor(sg.x) - 3, tz = Math.floor(sg.z)
  const none = { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }
  const tr = (data) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: Object.assign({ trigger_type: 'player_input', hotbar_slot: 0, hand: 'main_hand', held_item: none, player_pos: sg, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' }, data) } })
  const use = (x, y, z) => tr({ action_type: 'click_block', block_position: { x, y, z }, face: 1, click_pos: { x: 0.5, y: 1, z: 0.5 } })
  const select = async h => { c.queue('mob_equipment', { runtime_entity_id: rid, item: none, slot: h, selected_slot: h, window_id: 'inventory' }); await sleep(150) }
  const mapData = (id, n) => since('clientbound_map_item_data', n || 0).filter(p => BigInt(p.map_id) === id)

  // ---- an empty map ----
  await select(0)
  await pick('minecraft:empty_map', 1, 0)
  const m0 = count('clientbound_map_item_data')
  tr({ action_type: 'click_air', block_position: { x: 0, y: 0, z: 0 }, face: 255, click_pos: { x: 0, y: 0, z: 0 } })
  await sleep(600)
  const filled = Object.entries(hot).filter(([s, h]) => h[2] === ids['minecraft:filled_map'] && h[3] !== null)
  check('using an empty map gives a filled map naming its map (map_uuid)', filled.length === 1, short(hot))
  if (!filled.length) return finish()
  const [fs, fh] = filled[0]
  const id = fh[3]
  check('the server sends that map\'s data', mapData(id, m0).length > 0, short(since('clientbound_map_item_data', m0).map(p => p.map_id)))
  await select(+fs); await sleep(1200)
  const all = mapData(id, m0)
  const pixels = all.flatMap(p => p.pixels || []).filter(v => v !== 0).length
  check('holding it draws the terrain (pixels)', pixels > 1000, `${pixels} pixels in ${all.length} packets`)
  check('and shows the player\'s marker', all.some(p => (p.decorations || []).some(d => d.type === 'marker_white' || d.type === 0)), short(all.map(p => p.decorations)))
  const r0 = count('clientbound_map_item_data')
  c.queue('map_info_request', { map_id: id, client_pixels: [] }); await sleep(400)
  const again = mapData(id, r0)
  check('map_info_request gets the whole map again', again.some(p => (p.pixels || []).length === 16384), short(again.map(p => [p.width, p.height, (p.pixels || []).length])))

  // ---- cartography table ----
  await select(0)
  await pick('minecraft:cartography_table', 1, 0)
  use(tx, by - 1, tz); await sleep(300)
  const o0 = count('container_open')
  use(tx, by, tz); await sleep(400)
  const o = since('container_open', o0).find(p => p.window_type === 'cartography')
  check('the cartography table opens a cartography window', o, short(since('container_open', o0)))
  if (!o) return finish()
  const put = async (h, n, container, s) => {
    const r = await request([{ type_id: 'place', legacy_type_id: 1, count: n, source: slot('hotbar', h, (hot[h] || [0])[0]), destination: slot(container, s, 0) }])
    return [r, slotOf(r, container, s)]
  }
  let [r, d] = await put(+fs, 1, 'cartography_input', 12)
  check('the map goes into cartography_input', ok(r) && d && d.count === 1, short(r))
  const mapStack = d && d.item_stack_id
  // a map alone (Bedrock's rename) makes nothing
  r = await request([{ type_id: 'optional', legacy_type_id: 15, recipe_network_id: 0, filtered_string_index: 0 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('cartography_input', 12, mapStack) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 5, 0) }], ['Renamed'])
  check('a map alone (a rename) makes nothing', r && r.status === 'error', short(r))
  await pick('minecraft:glass_pane', 2, 2);
  [r, d] = await put(2, 1, 'cartography_additional', 13)
  check('a glass pane goes into cartography_additional', ok(r) && d && d.count === 1, short(r))
  r = await request([{ type_id: 'optional', legacy_type_id: 15, recipe_network_id: 0, filtered_string_index: 0 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('cartography_input', 12, mapStack) },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('cartography_additional', 13, d && d.item_stack_id) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 5, 0) }])
  await sleep(300)
  const locked = hot[5]
  check('locking is accepted and hands out a filled map', ok(r) && locked && locked[2] === ids['minecraft:filled_map'], short(r))
  check('the locked map is a new map', locked && locked[3] !== null && locked[3] !== id, short(locked))
  const lockedData = locked && locked[3] !== null ? mapData(locked[3]) : []
  check('whose data says locked', lockedData.length && lockedData.every(p => p.locked), short(lockedData.map(p => p.locked)))
  // copy: the locked map plus an empty map
  ;[r, d] = await put(5, 1, 'cartography_input', 12)
  const lockedStack = d && d.item_stack_id
  await pick('minecraft:empty_map', 1, 3);
  [r, d] = await put(3, 1, 'cartography_additional', 13)
  r = await request([{ type_id: 'optional', legacy_type_id: 15, recipe_network_id: 0, filtered_string_index: 0 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('cartography_input', 12, lockedStack) },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('cartography_additional', 13, d && d.item_stack_id) },
    { type_id: 'take', legacy_type_id: 0, count: 2, source: slot('creative_output', 50, 0), destination: slot('hotbar', 6, 0) }])
  await sleep(300)
  check('an empty map copies it: two of the same map', ok(r) && hot[6] && hot[6][1] === 2 && hot[6][3] === locked[3], short([r, hot[6]]))
  c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false })
  await sleep(300)
  finish()
})
