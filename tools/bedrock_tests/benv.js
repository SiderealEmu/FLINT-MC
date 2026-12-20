// Bedrock check of what the world does to players, against a survival-mode Flint: lava hurts
// and sets the player alight (the on-fire flag), burning goes on out of the lava, water puts
// it out, breath runs down under water (air data, breathing flag off) and comes back, and
// powder snow shows its freezing overlay.
// The server must read console commands from a file: node benv.js <port> <console file>
// appends "op BedEnv" to it.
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
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedEnv', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
  })
  c.on('error', e => console.log('ERR', e && e.message))
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  const rid = BigInt(start.runtime_entity_id)
  const spawn = start.player_position
  let eye = { x: spawn.x, y: spawn.y, z: spawn.z }
  const timer = setInterval(() => input(c, eye), 50)
  fs.appendFileSync(consoleFile, 'op BedEnv\n')
  await sleep(3500)   // the op, and spawn protection
  const run = async (cmd, ms) => {
    c.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(ms || 300)
  }
  const feetY = Math.round(spawn.y - 1.62)
  const X = Math.floor(spawn.x) + 3, Z = Math.floor(spawn.z) - 3, y = feetY
  const at = (dx, dy, dz) => `${X + dx} ${y + dy} ${Z + dz}`
  const mark = () => ({ a: (c.got.update_attributes || []).length, d: (c.got.set_entity_data || []).length })
  const healths = m => (c.got.update_attributes || []).slice(m.a).flatMap(p => p.attributes.filter(a => a.name === 'minecraft:health').map(a => a.current))
  const own = m => (c.got.set_entity_data || []).slice(m.d).filter(p => BigInt(p.runtime_entity_id) === rid).map(p => p.metadata)
  const flagsOf = md => { const f = md.find(x => x.key === 'flags'); return f ? short(f.value) : '' }
  const num = (md, re) => { const e = md.find(x => re.test(String(x.key))); return e === undefined ? undefined : Number(e.value) }

  await run('gamerule natural_health_regeneration false')
  await run(`fill ${at(-1, 0, -1)} ${at(1, 3, 1)} air`)

  // ---- lava ----
  await run(`setblock ${at(0, 0, 0)} lava`)
  let m = mark()
  eye = { x: X + 0.5, y: y + 1.62, z: Z + 0.5 }
  await sleep(500)
  let hp = healths(m), md = own(m)
  check('lava hurts (4 damage)', hp.length && Math.min(...hp) <= 16, short(hp))
  check('the player is shown on fire', md.some(x => /on_?fire":true/.test(flagsOf(x))), short(md.map(flagsOf)))
  await run(`setblock ${at(0, 0, 0)} air`)
  m = mark()
  await sleep(2200)
  hp = healths(m)
  check('out of the lava the player keeps burning', hp.length >= 2, short(hp))

  // ---- water ----
  m = mark()
  await run(`setblock ${at(0, 0, 0)} water`, 400)
  md = own(m)
  check('water puts the fire out', md.length && !/on_?fire":true/.test(flagsOf(md[md.length - 1])), short(md.map(flagsOf)))

  // ---- breath ----
  await run(`fill ${at(0, 0, 0)} ${at(0, 2, 0)} water`)
  m = mark()
  await sleep(2000)
  md = own(m)
  const airs = md.map(x => num(x, /^air(_supply)?$/)).filter(v => v !== undefined)
  check('breath runs down under water', airs.length && Math.min(...airs) < 270, short(airs.slice(-5)))
  check('and the bubble bar shows (breathing flag off)', md.length && !/breathing":true/.test(flagsOf(md[md.length - 1])), flagsOf(md[md.length - 1] || []))
  await run(`fill ${at(0, 0, 0)} ${at(0, 2, 0)} air`)
  m = mark()
  await sleep(1000)
  md = own(m)
  const back = md.map(x => num(x, /^air(_supply)?$/)).filter(v => v !== undefined)
  check('breath comes back in the air', back.length && back[back.length - 1] === 300, short(back.slice(-3)))

  // ---- powder snow ----
  await run(`fill ${at(0, 0, 0)} ${at(0, 1, 0)} powder_snow`)
  m = mark()
  await sleep(1500)
  md = own(m)
  const frost = md.map(x => num(x, /freez/)).filter(v => v !== undefined)
  check('powder snow shows the freezing overlay', frost.length && Math.max(...frost) > 0.1, short(frost.slice(-3)))
  await run(`fill ${at(0, 0, 0)} ${at(0, 1, 0)} air`)
  await run('gamerule natural_health_regeneration true')

  clearInterval(timer)
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.close()
  process.exit(pass === results.length ? 0 : 1)
}
main().catch(e => { console.log('ERROR', e); process.exit(1) })
