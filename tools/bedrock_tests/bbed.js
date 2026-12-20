// Bedrock bed check against Flint (flat creative world): the console puts a bed beside the
// player. Clicking it by day sets the spawn point (text and SetSpawnPosition) and says that
// sleeping only works at night; at night the player lies down (player_flags sleep bit and
// bed position in its actor data, moved onto the bed), the night is skipped after about
// 5 seconds (wake-up animation, the clock at the next morning), and the Leave Bed button
// (PlayerAction stop_sleeping) gets the player up at once.
// The server must read console commands from a file: node bbed.js <port> <console file>
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
const say = cmd => fs.appendFileSync(consoleFile, cmd + '\n')

let tick = 0n
function input(c, eye) {
  c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: eye, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  })
}

async function main() {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedSleeper', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  let eye = null
  let rid = null
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
    if (n === 'move_player' && rid !== null && BigInt(p.runtime_id) === rid) eye = { ...p.position }
  })
  c.on('error', e => console.log('ERR', e && e.message))
  let closed = false
  c.on('close', () => { closed = true })
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  rid = BigInt(start.runtime_entity_id)
  c.queue('set_local_player_as_initialized', { runtime_entity_id: start.runtime_entity_id })
  const sg = start.player_position
  eye = { ...sg }
  const timer = setInterval(() => { if (eye) input(c, eye) }, 50)
  const count = n => (c.got[n] || []).length
  const since = (n, i) => (c.got[n] || []).slice(i)
  const texts = i => since('text', i).map(short).join(' ')
  const own = i => since('set_entity_data', i).filter(p => BigInt(p.runtime_entity_id) === rid)
  const flags = i => own(i).flatMap(p => p.metadata.filter(m => m.key === 'player_flags').map(m => m.value))
  const bedPos = i => own(i).flatMap(p => p.metadata.filter(m => m.key === 'player_bed_position').map(m => m.value))
  const asleep = v => typeof v === 'number' ? (v & 2) !== 0 : !!(v && v.sleep)
  const woke = i => since('animate', i).filter(p => p.action_id === 'wake_up' && BigInt(p.runtime_entity_id) === rid)
  const use = (x, y, z) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: eye, click_pos: { x: 0.5, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })

  const x = Math.floor(sg.x), y = Math.round(sg.y - 1.62), z = Math.floor(sg.z)
  const bx = x + 2, bz = z
  say(`setblock ${bx} ${y} ${bz} minecraft:red_bed[facing=south,part=foot]`)
  say(`setblock ${bx} ${y} ${bz + 1} minecraft:red_bed[facing=south,part=head]`)
  await sleep(1200)

  // By day: the spawn point is set, but no sleeping.
  let t = count('text'), s = count('set_spawn_position'), a = count('set_entity_data')
  use(bx, y, bz); await sleep(500)
  check('clicking the bed by day says "Respawn point set"', /Respawn point set/.test(texts(t)), texts(t))
  const sp = since('set_spawn_position', s)
  check('and sends the spawn point (SetSpawnPosition at the bed)', sp.some(p => p.player_position && p.player_position.x === bx && p.player_position.z === bz + 1), short(sp))
  check('and "You can sleep only at night" as a tip', /sleep only at night/.test(texts(t)) && since('text', t).some(p => p.type === 'tip'), texts(t))
  check('without lying down', !flags(a).some(asleep), short(flags(a)))

  // At night: lie down, sleep through it, wake up in the morning.
  say('time set midnight')
  await sleep(600)
  t = count('text'); a = count('set_entity_data')
  let w = count('animate'), tm = count('set_time'), mv = count('move_player')
  use(bx, y, bz); await sleep(500)
  check('at night the player lies down (player_flags sleep bit)', flags(a).some(asleep), short(own(a)))
  check('with the bed position (the head)', bedPos(a).some(p => p && p.x === bx && p.y === y && p.z === bz + 1), short(bedPos(a)))
  const onto = since('move_player', mv).filter(p => BigInt(p.runtime_id) === rid).pop()
  check('moved onto the bed', onto && Math.abs(onto.position.x - (bx + 0.5)) < 0.01 && Math.abs(onto.position.z - (bz + 1.5)) < 0.01, short(onto))
  check('"Sleeping through this night" as a tip', /Sleeping through this night/.test(texts(t)), texts(t))
  const t0 = Date.now()
  while (Date.now() - t0 < 8000 && !woke(w).length) await sleep(50)
  const took = (Date.now() - t0 + 500) / 1000
  check('after about 5 seconds the player wakes up (wake_up animation)', woke(w).length && took > 4 && took < 6.5, took.toFixed(1) + ' s')
  await sleep(500)
  const times = since('set_time', tm).map(p => p.time)
  check('and it is morning (SetTime at the next day)', times.some(v => v >= 24000 && v % 24000 < 40), short(times))
  check('standing again (sleep bit cleared)', flags(a).length >= 2 && !asleep(flags(a).pop()), short(flags(a)))

  // Leave Bed.
  say('time set midnight')
  await sleep(600)
  use(bx, y, bz); await sleep(600)
  w = count('animate'); tm = count('set_time')
  c.queue('player_action', { runtime_entity_id: rid, action: 'stop_sleeping', position: { x: 0, y: 0, z: 0 }, result_position: { x: 0, y: 0, z: 0 }, face: 0 })
  const t1 = Date.now()
  while (Date.now() - t1 < 1500 && !woke(w).length) await sleep(50)
  await sleep(300)
  check('Leave Bed (PlayerAction stop_sleeping) gets the player up at once', woke(w).length, short(since('animate', w)))
  check('and the night goes on', !since('set_time', tm).some(p => p.time % 24000 < 1000), short(since('set_time', tm)))
  check('the client stayed connected', !closed)

  clearInterval(timer)
  for (const [name, ok, d] of results) console.log((ok ? 'PASS ' : 'FAIL ') + name + (ok ? '' : ' :: ' + d))
  console.log(results.every(r => r[1]) ? 'ALL PASS' : 'SOME FAILED')
  c.close()
  setTimeout(() => process.exit(0), 500)
}
main().catch(e => { console.log('ERROR', e); process.exit(1) })
