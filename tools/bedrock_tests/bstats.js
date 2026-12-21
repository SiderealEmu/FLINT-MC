// Bedrock statistics check against Flint. Bedrock has no statistics screen, but the server
// counts for every player alike (scoreboard criteria and the saved file use the counters).
// Counter walks four blocks, jumps, sneaks for a second, breaks two blocks, picks the drops
// up, places one, drops one, falls into the void and respawns, then leaves. The statistics
// file the server writes when a player leaves must hold all of that.
// usage: node bstats.js <port> <world folder>   (a survival server on a fresh flat world)
const bedrock = require('bedrock-protocol')
const fs = require('fs'), path = require('path')
const port = +process.argv[2], world = process.argv[3]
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

async function main() {
  const began = Date.now()
  // What the files held before, so that a second run on the same world counts from there.
  const dir = path.join(world, 'players', 'stats')
  const files = () => (fs.existsSync(dir) ? fs.readdirSync(dir) : []).map(f => path.join(dir, f))
  const read = f => JSON.parse(fs.readFileSync(f, 'utf8')).stats
  const old = Object.fromEntries(files().map(f => [f, read(f)]))
  const c = client('Counter')
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  await sleep(1500)
  const rid = BigInt(start.runtime_entity_id)
  const eye = { ...start.player_position }
  for (let i = 0; i < 5; i++) { input(c, eye); await sleep(50) }

  // Four blocks on foot, a quarter block a tick.
  for (let i = 0; i < 16; i++) { eye.x += 0.25; input(c, eye); await sleep(50) }
  // A jump: off the ground and up, then down again.
  for (const dy of [0.42, 0.75, 0.42]) { input(c, { x: eye.x, y: eye.y + dy, z: eye.z }, { input_data: [] }); await sleep(50) }
  input(c, eye); await sleep(100)
  // Sneaking for a second.
  for (let i = 0; i < 20; i++) { input(c, eye, { input_data: ['vertical_collision', 'sneaking'] }); await sleep(50) }
  for (let i = 0; i < 4; i++) { input(c, eye); await sleep(50) }

  // Break the block under the feet and the one beside it, then step into the hole for the drops.
  const feetY = Math.round((eye.y - 1.62) * 1000) / 1000
  const bx = Math.floor(eye.x), by = Math.floor(feetY) - 1, bz = Math.floor(eye.z)
  for (const x of [bx, bx + 1]) {
    input(c, eye, { block_action: [{ action: 'start_break', position: { x, y: by, z: bz }, face: 1 }] })
    for (let i = 0; i < 24; i++) { input(c, eye); await sleep(50) }
    input(c, eye, { block_action: [{ action: 'predict_break', position: { x, y: by, z: bz }, face: 1 }] })
    await sleep(300)
  }
  const low = { x: eye.x, y: eye.y - 1, z: eye.z }
  const inv0 = () => (c.got.inventory_slot || []).filter(p => (p.window_id === 'inventory' || p.window_id === 0) && p.slot === 0).pop()
  for (let i = 0; i < 80 && !(inv0() && inv0().item.count >= 2); i++) { input(c, low); await sleep(50) }
  const picked = inv0()
  check('both drops picked up', picked && picked.item.count === 2, short(picked && picked.item))
  // One goes back on the ground, one is thrown away.
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: bx + 2, y: by, z: bz }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: picked ? picked.item : undefined, player_pos: low, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(400)
  const left = inv0()
  check('one placed', left && left.item.count === 1, short(left && left.item))
  c.queue('item_stack_request', { requests: [{ request_id: -1, actions: [
    { type_id: 'drop', legacy_type_id: 3, count: 1, source: slot('hotbar', 0, left ? left.item.stack_id : 0), randomly: false }],
    custom_names: [], cause: 'chat_public' }] })
  await sleep(400)
  const dresp = (c.got.item_stack_response || []).flatMap(p => p.responses).find(r => r.request_id === -1)
  check('one dropped', dresp && dresp.status === 'ok', short(dresp))

  // Down into the void, dead, and back.
  let y = low.y
  for (let i = 0; i < 120 && !(c.got.death_info || []).length; i++) {
    y -= 3
    input(c, { x: low.x, y, z: low.z }, { input_data: [] })
    await sleep(50)
  }
  await sleep(300)
  check('died in the void', (c.got.death_info || []).length === 1)
  c.queue('respawn', { position: { x: 0, y: 0, z: 0 }, state: 2, runtime_entity_id: rid })
  await sleep(800)
  check('no decode errors', !c.log.length, c.log.join('; '))
  c.disconnect()

  // The file written when the player left (the newest one in the folder).
  let file
  for (let i = 0; i < 40 && !file; i++) {
    await sleep(100)
    const fresh = files().filter(f => fs.statSync(f).mtimeMs >= began)
    file = fresh.sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs)[0]
  }
  check('a statistics file was written when the player left', file, dir)
  const stats = file ? read(file) : {}, was = old[file] || {}
  const of = (s, type, name) => (s['minecraft:' + type] || {})['minecraft:' + name] || 0
  const get = (type, name) => of(stats, type, name) - of(was, type, name)
  const cust = n => get('custom', n)
  check('four blocks walked', cust('walk_one_cm') >= 380 && cust('walk_one_cm') <= 420, cust('walk_one_cm') + ' cm')
  check('one jump', cust('jump') === 1, String(cust('jump')))
  check('a second of sneaking', cust('sneak_time') >= 15 && cust('sneak_time') <= 30, cust('sneak_time') + ' ticks')
  check('two grass blocks mined', get('mined', 'grass_block') === 2, short(stats['minecraft:mined']))
  check('two dirt picked up', get('picked_up', 'dirt') === 2, short(stats['minecraft:picked_up']))
  check('one dirt used (placed)', get('used', 'dirt') === 1, short(stats['minecraft:used']))
  check('one dirt dropped', get('dropped', 'dirt') === 1 && cust('drop') === 1, short(stats['minecraft:dropped']) + ' drops ' + cust('drop'))
  // Five void hits of two hearts take twenty health: 200 tenths, and a little more from the
  // ground the way down goes through and for what health came back in between.
  check('one death, by the void', cust('deaths') === 1 && cust('damage_taken') >= 200 && cust('damage_taken') <= 320, 'deaths ' + cust('deaths') + ', damage taken ' + cust('damage_taken'))
  check('the clocks ran and death reset two', cust('play_time') > 150 && cust('play_time') === cust('total_world_time') && of(stats, 'custom', 'time_since_death') < 60 && of(stats, 'custom', 'time_since_rest') < 60,
    short({ play: cust('play_time'), world: cust('total_world_time'), death: of(stats, 'custom', 'time_since_death'), rest: of(stats, 'custom', 'time_since_rest') }))
  check('leaving counted', cust('leave_game') === 1, String(cust('leave_game')))

  for (const [n, ok, d] of results) console.log((ok ? 'PASS ' : 'FAIL ') + n + (d ? '  [' + d + ']' : ''))
  console.log(results.filter(r => r[1]).length + '/' + results.length + ' passed')
  setTimeout(() => process.exit(0), 300)
}
main()
setTimeout(() => { console.log('TIMEOUT'); for (const [n, ok, d] of results) console.log((ok ? 'PASS ' : 'FAIL ') + n + '  ' + d); process.exit(1) }, 60000)
