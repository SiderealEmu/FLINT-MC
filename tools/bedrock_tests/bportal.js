// Bedrock portal check against Flint (creative): the console builds an obsidian frame and
// lights it with fire; the player walks in and should get ChangeDimension to the Nether with
// the travel sound, come back through to the same portal, take an end portal to the End's
// platform, and get the credits (ShowCredits) on the way out of the End, after which the
// client's end-of-credits reply respawns it in the overworld.
// The server must read console commands from a file: node bportal.js <port> <console file>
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
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedPortal', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  let eye = null
  let rid = null
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
    // Like a real client: go where the server puts us.
    // Like a real client: the loading screen ends once the new dimension is shown.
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
  const changes = () => c.got.change_dimension || []
  const waitChange = async (n, ms) => {
    const end = Date.now() + ms
    while (Date.now() < end && changes().length <= n) await sleep(50)
    return changes()[n]
  }

  // A stone floor in the air above spawn, an obsidian frame on it (portal blocks at x 91..92,
  // y 201..203, z -40), and fire inside it.
  say('execute in minecraft:overworld run tp BedPortal 92.0 201 -37.5')
  await sleep(1500)
  say('fill 88 199 -43 95 199 -37 minecraft:stone')
  say('fill 90 200 -40 93 204 -40 minecraft:obsidian')
  say('fill 91 201 -40 92 203 -40 minecraft:air')
  say('setblock 91 201 -40 minecraft:fire')
  await sleep(1500)

  let n = changes().length
  eye = { x: 92.0, y: 201 + EYE, z: -39.5 }
  const cd = await waitChange(n, 8000)
  check('walking into the lit portal changes dimension to the Nether', cd && cd.dimension === 1, short(cd))
  await sleep(1000)
  check('the portal travel sound plays', (c.got.level_sound_event || []).some(p => p.sound_id === 'portal.travel'), short((c.got.level_sound_event || []).slice(-3)))
  const exit = cd ? { ...cd.position } : null
  check('the exit portal is near 92/8, -40/8', exit && Math.abs(exit.x - 11.5) <= 18 && Math.abs(exit.z + 5) <= 18, short(exit))

  // Standing in the exit portal doesn't send the player back.
  n = changes().length
  await sleep(2000)
  check('standing in the exit portal keeps the player in the Nether', changes().length === n)

  // Out of it, back in: home to the first portal, at the same spot.
  eye = { x: exit.x, y: exit.y, z: exit.z + 3 }
  await sleep(1000)
  eye = { ...exit }
  const back = await waitChange(n, 8000)
  check('back through: the overworld', back && back.dimension === 0, short(back))
  check('out of the first portal', back && Math.abs(back.position.x - 92.0) < 0.7 && Math.abs(back.position.y - (201 + EYE)) < 1.3 && Math.abs(back.position.z + 39.5) < 0.01, short(back && back.position))

  // An end portal leads to the End's obsidian platform.
  eye = { x: 92.0, y: 201 + EYE, z: -37.5 }
  await sleep(1000)
  say('setblock 96 210 -32 minecraft:end_portal')
  say('tp BedPortal 96.5 210 -29.5')
  await sleep(1500)
  n = changes().length
  eye = { x: 96.5, y: 210 + EYE, z: -31.5 }
  const ce = await waitChange(n, 6000)
  check('an end portal changes dimension to the End', ce && ce.dimension === 2, short(ce))
  check('onto the platform at 100.5 49 0.5', ce && Math.abs(ce.position.x - 100.5) < 0.01 && Math.abs(ce.position.y - (49 + EYE)) < 0.01 && Math.abs(ce.position.z - 0.5) < 0.01, short(ce && ce.position))
  await sleep(2000)

  // The first way out of the End rolls the credits; the client's reply respawns the player.
  say('execute in minecraft:the_end run setblock 100 49 0 minecraft:end_portal')
  let credits
  for (let i = 0; i < 60 && !credits; i++) { await sleep(50); credits = (c.got.show_credits || [])[0] }
  check('the credits roll (ShowCredits, start)', credits && Number(credits.status) === 0, short(credits) + ' ' + Object.keys(c.got).join(','))
  n = changes().length
  c.queue('show_credits', { runtime_entity_id: start.runtime_entity_id, status: 1 })
  const home = await waitChange(n, 6000)
  check('after the credits: back to the overworld', home && home.dimension === 0, short(home))
  check('the client stayed connected', !closed)

  clearInterval(timer)
  for (const [name, ok, d] of results) console.log((ok ? 'PASS ' : 'FAIL ') + name + (ok ? '' : ' :: ' + d))
  console.log(results.every(r => r[1]) ? 'ALL PASS' : 'SOME FAILED')
  c.close()
  setTimeout(() => process.exit(0), 500)
}
main().catch(e => { console.log('ERROR', e); process.exit(1) })
