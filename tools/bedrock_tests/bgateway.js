// Bedrock end gateway check against Flint: the console puts a gateway with no exit yet in the
// End at 96 75 0; walking into it moves the player about 1024 blocks out (MovePlayer, same
// dimension), and a second trip after the cooldown lands at the same spot.
// The server must read console commands from a file: node bgateway.js <port> <console file>
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
const say = cmd => fs.appendFileSync(consoleFile, cmd + '\n')
const EYE = 1.62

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
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedGater', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  let eye = null
  let rid = null
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
    if (n === 'change_dimension') {
      eye = { ...p.position }
      if (p.loading_screen_id !== undefined) setTimeout(() => c.queue('serverbound_loading_screen', { type: 2, loading_screen_id: p.loading_screen_id }), 200)
    }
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
  eye = { ...start.player_position }
  const timer = setInterval(() => { if (eye) input(c, eye) }, 50)
  const moves = () => (c.got.move_player || []).filter(p => BigInt(p.runtime_id) === rid)
  const waitMove = async (n, ms) => {
    const end = Date.now() + ms
    while (Date.now() < end && moves().length <= n) await sleep(50)
    return moves()[n]
  }

  say('execute in minecraft:the_end run tp BedGater 96.5 75 4.5')
  let cd
  for (let i = 0; i < 120 && !cd; i++) { await sleep(50); cd = (c.got.change_dimension || [])[0] }
  check('in the End', cd && cd.dimension === 2, short(cd))
  await sleep(3000)
  say('execute in minecraft:the_end run setblock 96 75 0 minecraft:end_gateway')
  await sleep(800)

  let n = moves().length
  eye = { x: 96.5, y: 75 + EYE, z: 0.5 }
  const first = await waitMove(n, 15000)
  check('walking in moves the player about 1024 blocks out along +x', first && first.position.x > 700 && Math.abs(first.position.z) < 48, short(first && first.position))
  check('in the same dimension', (c.got.change_dimension || []).length === 1)
  await sleep(2500)

  say('execute in minecraft:the_end run tp BedGater 96.5 75 4.5')
  await sleep(3000)
  n = moves().length
  eye = { x: 96.5, y: 75 + EYE, z: 0.5 }
  const second = await waitMove(n, 6000)
  const same = first && second && ['x', 'y', 'z'].every(k => Math.abs(first.position[k] - second.position[k]) < 0.001)
  check('a second trip lands at the same spot', same, short(second && second.position))
  check('the client stayed connected', !closed)

  clearInterval(timer)
  for (const [name, ok, d] of results) console.log((ok ? 'PASS ' : 'FAIL ') + name + (ok ? '' : ' :: ' + d))
  console.log(results.every(r => r[1]) ? 'ALL PASS' : 'SOME FAILED')
  c.close()
  setTimeout(() => process.exit(0), 500)
}
main().catch(e => { console.log('ERROR', e); process.exit(1) })
