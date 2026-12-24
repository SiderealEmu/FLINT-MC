// The Bedrock side of tools/backup_bot.py, which moves these players about and takes the world
// back to a backup and forward again: they stay connected and are put where they belong.
// usage: node bbackup.js <port> [seconds]   (start it first; offline mode, creative, flat)
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const secs = +(process.argv[3] || 60)
let bad = 0
function check(name, ok, detail) { if (!ok) bad++; console.log((ok ? 'PASS ' : 'FAIL ') + name + (ok || detail === undefined ? '' : '  ' + short(detail))) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

function bot(name) {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.bad = []; c.trail = []; c.logins = 0; c.tick = 0n; c.name = name
  const go = (p, how, dim) => { c.pos = { ...p }; c.trail.push({ how, dim, at: [p.x, p.y, p.z].map(v => Math.round(v * 10) / 10) }) }
  c.on('error', e => c.bad.push('error ' + (e && e.message)))
  c.on('kick', e => c.bad.push('kick ' + short(e)))
  c.on('close', () => c.bad.push('closed'))
  c.on('start_game', p => { c.logins++; c.pos = p.player_position; c.rid = BigInt(p.runtime_entity_id) })
  c.on('move_player', p => { if (BigInt(p.runtime_id) === c.rid && p.mode !== 'rotation') go(p.position, 'teleport') })
  c.on('change_dimension', p => {
    // (The feet, unlike everywhere else.)
    go({ ...p.position, y: p.position.y + 1.62 }, 'dimension', p.dimension)
    c.queue('player_action', { runtime_entity_id: c.rid, action: 'dimension_change_ack', position: { x: 0, y: 0, z: 0 }, result_position: { x: 0, y: 0, z: 0 }, face: 0 })
  })
  c.once('spawn', () => {
    c.queue('set_local_player_as_initialized', { runtime_entity_id: c.rid })
    c.timer = setInterval(() => {
      c.queue('player_auth_input', {
        pitch: 0, yaw: 0, position: c.pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
        input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
        interact_rotation: { x: 0, z: 0 }, tick: c.tick++, delta: { x: 0, y: 0, z: 0 },
        analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
      })
    }, 50)
  })
  return c
}

async function main() {
  const [a, b] = [bot('bed_0'), bot('bed_1')]
  await sleep(secs * 1000)
  for (const c of [a, b]) {
    console.log(c.name, short(c.trail))
    check(`${c.name} stayed connected, with one login`, !c.bad.length && c.logins === 1, [c.bad, c.logins])
  }
  const near = (t, x, z) => t && Math.abs(t.at[0] - x) < 1 && Math.abs(t.at[2] - z) < 1
  const [one, two] = [a.trail, b.trail]
  // Away, back to where it was when the backup was taken, and away again.
  const far = one.findIndex(t => near(t, 200.5, 200.5))
  check('bed_0 was sent back and forward again', far >= 0 && one.length >= far + 3 && !near(one[far + 1], 200.5, 200.5) && near(one[one.length - 1], 200.5, 200.5), one)
  const dims = two.filter(t => t.how === 'dimension').map(t => t.dim)
  check('bed_1 went to the Nether, back and there again', short(dims) === short([dims[0], dims[1], dims[0]]) && dims[0] !== dims[1], dims)
  check('and is where it was in it', near(two[two.length - 1], 25.5, 20.5), two[two.length - 1])
  console.log(bad ? 'FAILED' : 'ALL OK')
  process.exit(bad ? 1 : 0)
}
main()
