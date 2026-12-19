// Bedrock mob effect check against a creative-mode Flint: drinking a potion of swiftness
// (MobEffect add, the movement attribute), a golden apple (regeneration, absorption and its
// attribute), a potion of invisibility (another player sees the invisible flag and the
// packed visible effects), and milk (MobEffect remove for each, speed and absorption back).
// usage: node bfx.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

function client(name) {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.hot = {}
  c.on('packet', d => {
    const name = d.data.name, p = d.data.params;
    (c.got[name] = c.got[name] || []).push(p)
    if (name === 'item_stack_response') {
      for (const r of p.responses) {
        if (r.status !== 'ok') continue
        for (const g of r.containers || []) {
          if (g.slot_type.container_id !== 'hotbar' && g.slot_type.container_id !== 'hotbar_and_inventory') continue
          for (const s of g.slots) if (s.slot < 9) c.hot[s.slot] = [s.item_stack_id || 0, s.count]
        }
      }
    } else if (name === 'inventory_slot' && p.window_id === 'inventory' && p.slot < 9) {
      c.hot[p.slot] = [p.item.stack_id || 0, p.item.network_id ? p.item.count : 0]
    } else if (name === 'inventory_content' && p.window_id === 'inventory') {
      p.input.slice(0, 9).forEach((it, i) => { c.hot[i] = [it.stack_id || 0, it.network_id ? it.count : 0] })
    }
  })
  c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })
  return c
}

const c = client('Drinker')
let w = null
let reqId = -1
const responses = () => (c.got.item_stack_response || []).flatMap(p => p.responses)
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
const since = (cl, name, n) => (cl.got[name] || []).slice(n)
const count = (cl, name) => (cl.got[name] || []).length

c.once('spawn', async () => {
  await sleep(1500)
  const rid = BigInt(c.entityId || (c.got.start_game && c.got.start_game[0].runtime_entity_id) || 0)
  const reg = c.got.item_registry && c.got.item_registry[0]
  const ids = {}
  for (const e of (reg && reg.itemstates) || []) ids[e.name] = e.runtime_id
  const creative = c.got.creative_content[0].items
  const pick = async (name, meta) => {
    const e = creative.find(x => x.item.network_id === ids[name] && (meta === undefined || x.item.metadata === meta))
    if (!e) { check(`${name}:${meta} in the creative inventory`, false); return 0 }
    const h = c.hot[0]
    if (h && h[1] > 0) await request([{ type_id: 'destroy', legacy_type_id: 4, count: h[1], source: slot('hotbar', 0, h[0]) }])
    await request([{ type_id: 'craft_creative', legacy_type_id: 12, item_id: e.entry_id, times_crafted: 1 },
      { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 0, 0) }])
    return e.item
  }
  const pos = c.got.start_game[0].player_position
  const drink = async (item) => {
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_air', trigger_type: 'player_input', block_position: { x: 0, y: 0, z: 0 }, face: 255, hotbar_slot: 0, hand: 'main_hand',
        held_item: item, player_pos: pos, click_pos: { x: 0, y: 0, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(2000)
  }
  const effects = n => since(c, 'mob_effect', n).filter(p => BigInt(p.runtime_entity_id) === rid)
  const attrs = (n, name) => since(c, 'update_attributes', n).flatMap(p => p.attributes).filter(a => a.name === name)

  // Swiftness (Bedrock potion 14).
  let item = await pick('minecraft:potion', 14)
  let m0 = count(c, 'mob_effect'), a0 = count(c, 'update_attributes')
  await drink(item)
  let e = effects(m0).find(p => p.effect_id === 1)
  check('swiftness: MobEffect add Speed I for 3:00', e && (e.event_id === 'add' || e.event_id === 1) && e.amplifier === 0 && e.duration === 3600, short(effects(m0)))
  let mv = attrs(a0, 'minecraft:movement').pop()
  check('and movement speed 0.12', mv && Math.abs(mv.current - 0.12) < 1e-4, short(mv))

  // Golden apple.
  item = await pick('minecraft:golden_apple')
  m0 = count(c, 'mob_effect'); a0 = count(c, 'update_attributes')
  await drink(item)
  const got = Object.fromEntries(effects(m0).map(p => [p.effect_id, [p.amplifier, p.duration]]))
  check('golden apple: Regeneration II and Absorption', short(got[10]) === '[1,100]' && short(got[22]) === '[0,2400]', short(got))
  const ab = attrs(a0, 'minecraft:absorption').pop()
  check('with two absorption hearts', ab && ab.current === 4, short(ab))

  // Invisibility (potion 7), watched by another player.
  w = client('Seer')
  await new Promise(r => w.once('spawn', r))
  await sleep(1200)
  const d0 = count(w, 'set_entity_data')
  const added = (w.got.add_player || []).find(p => p.username === 'Drinker')
  const drid = added && BigInt(added.runtime_id)
  item = await pick('minecraft:potion', 7)
  await drink(item)
  const seen = since(w, 'set_entity_data', d0).filter(p => BigInt(p.runtime_entity_id) === drid).pop()
  const meta = seen ? seen.metadata : []
  const flags = meta.find(x => x.key === 'flags')
  const vis = meta.find(x => x.key === 'visible_mob_effects')
  check('another player sees the invisible flag', flags && short(flags).includes('"invisible":true'), short(seen))
  check('and the visible effects (packed ids)', vis && BigInt(vis.value) !== 0n, short(vis))
  const spawnVis = added && added.metadata.find(x => x.key === 'visible_mob_effects')
  check('the watcher saw the earlier effects on spawn', spawnVis && BigInt(spawnVis.value) !== 0n, short(spawnVis))

  // Milk.
  item = await pick('minecraft:milk_bucket')
  m0 = count(c, 'mob_effect'); a0 = count(c, 'update_attributes')
  await drink(item)
  const removed = effects(m0).filter(p => p.event_id === 'remove' || p.event_id === 3).map(p => p.effect_id).sort((x, y) => x - y)
  check('milk: MobEffect remove for each effect', removed.includes(1) && removed.includes(22) && removed.includes(14), short(removed))
  mv = attrs(a0, 'minecraft:movement').pop()
  check('movement speed back to 0.1', mv && Math.abs(mv.current - 0.1) < 1e-4, short(mv))
  const ab2 = attrs(a0, 'minecraft:absorption').pop()
  check('absorption gone', ab2 && ab2.current === 0, short(ab2))
  await sleep(300)
  const after = since(w, 'set_entity_data', d0).filter(p => BigInt(p.runtime_entity_id) === drid).pop()
  check('the watcher sees it visible again', after && !short(after.metadata).includes('"invisible":true'), short(after))
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); if (w) w.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('timeout'); finish() }, 60000)
