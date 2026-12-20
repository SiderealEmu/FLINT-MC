// Bedrock check of falling blocks against a survival-mode Flint: sand set in the air falls as
// a minecraft:falling_block actor showing the sand (variant = the sand's block runtime id),
// lands as sand and the actor goes; concrete powder sets in water; an anvil hurts the player
// it lands on, with the anvil landing level event.
// The server must read console commands from a file: node bfall.js <port> <console file>
// appends "op BedFall" to it.
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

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
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedFall', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
  })
  c.on('error', e => console.log('ERR', e && e.message))
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  const spawn = start.player_position
  let eye = { x: spawn.x, y: spawn.y, z: spawn.z }
  const timer = setInterval(() => input(c, eye), 50)
  fs.appendFileSync(consoleFile, 'op BedFall\n')
  await sleep(3500)   // the op, and spawn protection
  const run = async (cmd, ms) => {
    c.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(ms || 300)
  }
  const feetY = Math.round(spawn.y - 1.62)
  const X = Math.floor(spawn.x) - 4, Z = Math.floor(spawn.z) + 6, y = feetY
  const at = (dx, dy, dz) => `${X + dx} ${y + dy} ${Z + dz}`
  const mark = () => Object.fromEntries(Object.entries(c.got).map(([k, v]) => [k, v.length]))
  const since = (m, n) => (c.got[n] || []).slice(m[n] || 0)
  const updatesAt = (m, dx, dy, dz) => since(m, 'update_block').filter(p => p.position.x === X + dx && p.position.y === y + dy && p.position.z === Z + dz).map(p => p.block_runtime_id)
  const healths = m => since(m, 'update_attributes').flatMap(p => p.attributes.filter(a => a.name === 'minecraft:health').map(a => a.current))

  await run('gamerule natural_health_regeneration false')
  await run(`fill ${at(-1, 0, -1)} ${at(6, 10, 1)} air`)

  // ---- sand falls and lands ----
  let m = mark()
  await run(`setblock ${at(0, 7, 0)} sand`, 400)
  const sand = updatesAt(m, 0, 7, 0)[0]
  const actors = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:falling_block')
  const variant = actors.length ? actors[0].metadata.find(x => x.key === 'variant') : undefined
  check('sand in the air falls as a falling_block actor', actors.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  check('showing the sand block', variant && sand !== undefined && Number(variant.value) === sand, short([variant, sand]))
  await sleep(1500)
  check('it lands on the ground as sand', sand !== undefined && updatesAt(m, 0, 0, 0).includes(sand), short(updatesAt(m, 0, 0, 0)))
  const gone = since(m, 'remove_entity').map(p => String(p.entity_id_self))
  check('and the actor goes', actors.length && gone.includes(String(actors[0].unique_id)), short(gone))

  // ---- concrete powder sets in water ----
  await run(`setblock ${at(2, -1, 0)} water`)
  m = mark()
  await run(`setblock ${at(2, 5, 0)} red_concrete_powder`, 300)
  const powder = updatesAt(m, 2, 5, 0)[0]
  await sleep(1500)
  const set = updatesAt(m, 2, -1, 0)
  check('concrete powder sets in the water it lands in', set.length && set[set.length - 1] !== powder, short([set, powder]))

  // ---- an anvil hurts the player ----
  eye = { x: X + 4.5, y: y + 1.62, z: Z + 0.5 }
  await sleep(400)
  m = mark()
  await run(`setblock ${at(4, 5, 0)} anvil`, 2000)
  const hp = healths(m)
  check('a falling anvil hurts the player it lands on', hp.length && Math.min(...hp) <= 12, short(hp))
  const evs = since(m, 'level_event').map(p => p.event)
  check('with the anvil landing sound', evs.some(e => e === 1022 || /anvil_(land|fall)/i.test(String(e))), short(evs))
  await run('gamerule natural_health_regeneration true')

  clearInterval(timer)
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.close()
  process.exit(pass === results.length ? 0 : 1)
}
main().catch(e => { console.log('ERROR', e); process.exit(1) })
