// Bedrock survival check against Flint: two offline clients (Miner and Watcher).
// Miner breaks the block under it, steps into the hole to pick the drop up, moves it with an
// item stack request, drops it with another, asks for a creative item (refused in survival),
// falls into the void, dies and respawns. Watcher must see the item entities, the pickup,
// Miner's held item, the hurt and the death.
// usage: node bsurv.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }

function client(name) {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.log = []
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
  })
  c.on('error', e => { console.log(name, 'ERR', e && e.message); c.log.push('ERR ' + (e && e.message)) })
  c.on('kick', e => console.log(name, 'KICK', short(e)))
  return c
}

let tick = 0n
function input(c, pos, extra) {
  const p = Object.assign({
    pitch: 90, yaw: 0, position: { x: pos.x, y: pos.y, z: pos.z }, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 90, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: -1, z: 0 }, raw_move_vector: { x: 0, z: 0 },
  }, extra || {})
  c.queue('player_auth_input', p)
}
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }
function count(c, n) { return (c.got[n] || []).length }

async function main() {
  const watcher = client('Watcher')
  watcher.once('start_game', p => { watcher.startGame = p })
  await new Promise(r => watcher.once('spawn', r))
  await sleep(500)
  // Walk the Watcher a few blocks away so it cannot pick up the Miner's drops itself.
  const wp = watcher.startGame.player_position
  for (let i = 1; i <= 10; i++) { input(watcher, { x: wp.x + i * 0.4, y: wp.y, z: wp.z + i * 0.4 }); await sleep(50) }
  const miner = client('Miner')
  let start
  miner.once('start_game', p => { start = p })
  await new Promise(r => miner.once('spawn', r))
  await sleep(1500)
  const rid = BigInt(start.runtime_entity_id)
  // Mobs send health attributes too: keep only the miner's own.
  const own = p => BigInt(p.runtime_entity_id) === rid
  const eye = start.player_position
  const feet = { x: eye.x, y: Math.round((eye.y - 1.62) * 1000) / 1000, z: eye.z }
  console.log('Miner spawned at', short(eye), 'rid', rid)

  // Join state.
  const contents = miner.got.inventory_content || []
  check('inventory windows sent (main, offhand, armor)', contents.length >= 3, contents.map(x => x.window_id).join(','))
  const attrs = (miner.got.update_attributes || []).flatMap(p => p.attributes.map(a => a.name))
  check('health and hunger attributes sent', attrs.includes('minecraft:health') && attrs.includes('minecraft:player.hunger'), attrs.join(','))
  const creative = (miner.got.creative_content || [])[0]
  check('creative inventory decodes', creative && creative.items.length > 1500, creative ? creative.items.length + ' items, ' + creative.groups.length + ' groups' : 'none')

  // Stand still a moment, then break the block under the feet.
  for (let i = 0; i < 5; i++) { input(miner, eye); await sleep(50) }
  const bx = Math.floor(feet.x), by = Math.floor(feet.y) - 1, bz = Math.floor(feet.z)
  input(miner, eye, { block_action: [{ action: 'start_break', position: { x: bx, y: by, z: bz }, face: 1 }] })
  for (let i = 0; i < 24; i++) { input(miner, eye); await sleep(50) }
  input(miner, eye, { block_action: [{ action: 'predict_break', position: { x: bx, y: by, z: bz }, face: 1 }] })
  await sleep(200)
  input(miner, eye, { block_action: [{ action: 'start_break', position: { x: bx + 1, y: by, z: bz }, face: 1 }] })
  for (let i = 0; i < 24; i++) { input(miner, eye); await sleep(50) }
  input(miner, eye, { block_action: [{ action: 'predict_break', position: { x: bx + 1, y: by, z: bz }, face: 1 }] })
  await sleep(400)
  const broke = (miner.got.update_block || []).some(p => p.position.x === bx && p.position.y === by && p.position.z === bz)
  check('block broken by Bedrock mining', broke)
  check('Watcher sees the drop', count(watcher, 'add_item_entity') >= 1)
  check('Watcher sees break particles', (watcher.got.level_event || []).some(p => p.event === 'particle_destroy' || p.event === 2001 || String(p.event).includes('destroy')),
    short((watcher.got.level_event || []).map(p => p.event)))

  // Step into the hole to pick the drop up.
  const low = { x: eye.x, y: eye.y - 1, z: eye.z }
  const inv0 = () => (miner.got.inventory_slot || []).filter(p => (p.window_id === 'inventory' || p.window_id === 0) && p.slot === 0).pop()
  for (let i = 0; i < 80 && !(inv0() && inv0().item.count >= 2); i++) { input(miner, low); await sleep(50) }
  const picked = inv0()
  check('both drops picked up into the hotbar', picked && picked.item.network_id !== 0 && picked.item.count === 2, short(picked && picked.item))
  check('Watcher sees the pickup', count(watcher, 'take_item_entity') >= 1)
  const held = (watcher.got.mob_equipment || []).find(p => BigInt(p.runtime_entity_id) === rid && p.item.network_id !== 0)
  check("Watcher sees Miner's held item", held, short(held && held.item))
  // Place one back on the surface next to the holes (InventoryTransaction item use on a block).
  const heldItem = picked ? picked.item : { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }
  miner.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: bx + 2, y: by, z: bz }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: heldItem, player_pos: low, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(400)
  const placed = (watcher.got.update_block || []).find(p => p.position.x === bx + 2 && p.position.y === by + 1 && p.position.z === bz)
  check('block placed from the hotbar', placed, short(placed))
  const afterPlace = inv0()
  check('placing used one item', afterPlace && afterPlace.item.count === 1, short(afterPlace && afterPlace.item))
  const stackId = afterPlace ? afterPlace.item.stack_id : 0

  // Move it from hotbar slot 0 into inventory slot 9.
  miner.queue('item_stack_request', { requests: [{ request_id: -1, actions: [
    { type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 0, stackId), destination: slot('inventory', 9, 0) }],
    custom_names: [], cause: 'chat_public' }] })
  await sleep(400)
  const resp = (miner.got.item_stack_response || []).flatMap(p => p.responses).find(r => r.request_id === -1)
  const conts = resp && resp.containers || []
  const s9 = conts.flatMap(c => c.slots).find(s => s.slot === 9)
  check('item stack request accepted', resp && resp.status === 'ok' && s9 && s9.count === 1, short(resp))

  // Drop it from slot 9.
  const before = count(watcher, 'add_item_entity')
  miner.queue('item_stack_request', { requests: [{ request_id: -3, actions: [
    { type_id: 'drop', legacy_type_id: 3, count: 1, source: slot('inventory', 9, s9 ? s9.item_stack_id : 0), randomly: false }],
    custom_names: [], cause: 'chat_public' }] })
  await sleep(400)
  const dresp = (miner.got.item_stack_response || []).flatMap(p => p.responses).find(r => r.request_id === -3)
  check('drop request accepted', dresp && dresp.status === 'ok', short(dresp))
  check('dropped item appears', count(watcher, 'add_item_entity') > before)

  // A creative pick is refused in survival.
  miner.queue('item_stack_request', { requests: [{ request_id: -5, actions: [
    { type_id: 'craft_creative', legacy_type_id: 12, item_id: 1, times_crafted: 1 },
    { type_id: 'take', legacy_type_id: 0, count: 64, source: slot('creative_output', 50, 0), destination: slot('hotbar', 3, 0) }],
    custom_names: [], cause: 'chat_public' }] })
  await sleep(300)
  const cresp = (miner.got.item_stack_response || []).flatMap(p => p.responses).find(r => r.request_id === -5)
  check('creative pick refused in survival', cresp && cresp.status === 'error', short(cresp))

  // Watcher punches Miner. New players start scattered around the world spawn (the game
  // rule respawn_radius), so the Watcher walks up to the Miner first.
  let wpos = { x: wp.x + 4, y: wp.y, z: wp.z + 4 }
  for (let i = 0; i < 400; i++) {
    const dx = eye.x - wpos.x, dz = eye.z - wpos.z, d = Math.hypot(dx, dz)
    if (d <= 2.5) break
    const step = Math.min(0.4, d - 2.5)
    wpos = { x: wpos.x + dx / d * step, y: wpos.y, z: wpos.z + dz / d * step }
    input(watcher, wpos)
    await sleep(50)
  }
  await sleep(200)
  const wid = BigInt(watcher.startGame.runtime_entity_id)
  const hpBefore = (miner.got.update_attributes || []).length
  watcher.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: rid, action_type: 'attack', hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 } } } })
  await sleep(400)
  const hp = (miner.got.update_attributes || []).slice(hpBefore).filter(own).flatMap(p => p.attributes.filter(a => a.name === 'minecraft:health').map(a => a.current))
  check('punch from a Bedrock player hurts', hp.includes(19), hp.join(','))

  // Fall into the void.
  let y = low.y
  for (let i = 0; i < 120 && !(miner.got.death_info || []).length; i++) {
    y -= 3
    input(miner, { x: low.x, y, z: low.z }, { input_data: [] })
    await sleep(50)
  }
  await sleep(300)
  const death = (miner.got.death_info || [])[0]
  check('death screen info sent', death, short(death))
  const healths = (miner.got.update_attributes || []).filter(own).flatMap(p => p.attributes.filter(a => a.name === 'minecraft:health').map(a => a.current))
  check('health reached 0', healths.includes(0), healths.join(','))
  check('Watcher sees the hurt', (watcher.got.entity_event || []).some(p => BigInt(p.runtime_entity_id) === rid && (p.event_id === 'hurt_animation' || p.event_id === 2)),
    short((watcher.got.entity_event || []).map(p => p.event_id)))
  check('Watcher sees the death', (watcher.got.entity_event || []).some(p => BigInt(p.runtime_entity_id) === rid && (p.event_id === 'death_animation' || p.event_id === 3)))

  // Respawn.
  miner.queue('respawn', { position: { x: 0, y: 0, z: 0 }, state: 2, runtime_entity_id: rid })
  await sleep(600)
  const rs = (miner.got.respawn || []).find(p => p.state === 1)
  check('respawn position sent', rs, short(rs))
  const after = (miner.got.update_attributes || []).filter(own).flatMap(p => p.attributes.filter(a => a.name === 'minecraft:health').map(a => a.current))
  check('health restored', after[after.length - 1] === 20, after.slice(-3).join(','))
  check('no decode errors', !miner.log.length && !watcher.log.length, miner.log.concat(watcher.log).join('; '))

  for (const [n, ok, d] of results) console.log((ok ? 'PASS ' : 'FAIL ') + n + (d ? '  [' + d + ']' : ''))
  console.log(results.filter(r => r[1]).length + '/' + results.length + ' passed')
  miner.disconnect(); watcher.disconnect()
  setTimeout(() => process.exit(0), 300)
}
main()
setTimeout(() => { console.log('TIMEOUT'); for (const [n, ok, d] of results) console.log((ok ? 'PASS ' : 'FAIL ') + n + '  ' + d); process.exit(1) }, 60000)
