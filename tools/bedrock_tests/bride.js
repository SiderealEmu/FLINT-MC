// Mobs riding mobs on a Bedrock client: run it while tools/ride_bot.py (Java) summons a pig
// on a cow and a baby zombie on a chicken, kills the pig, then the chicken. Checks the seat
// links (SetActorLink), the riders' seat offsets (rider_seat_position) and riding flags, and
// that the zombie stops riding once the chicken is gone.
// usage: node bride.js <port>   (start it about 5 seconds before ride_bot.py; it stops 5
// seconds after the second cow appears, or after 100 seconds)
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Watcher', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}, log = []
c.on('packet', (des) => { const n = des.data.name; (got[n] = got[n] || []).push(des.data.params) })
c.on('error', e => log.push('ERR ' + (e && e.message)))
let sg = null, tick = 0n
c.on('start_game', p => { sg = p })
c.on('spawn', () => {
  c.queue('set_local_player_as_initialized', { runtime_entity_id: 1n })
  setInterval(() => {
    if (!sg) return
    c.queue('player_auth_input', {
      pitch: 0, yaw: 0, position: sg.player_position, move_vector: { x: 0, z: 0 }, head_yaw: 0,
      input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
      interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
      analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
    })
  }, 50)
})
const big = x => typeof x === 'bigint' ? x.toString() : x
const rid = p => BigInt(p.runtime_entity_id ?? p.runtime_id ?? -1)
function metas(id) {
  const out = []
  for (const p of got.add_entity || []) if (rid(p) === id) out.push(...p.metadata)
  for (const p of got.set_entity_data || []) if (rid(p) === id) out.push(...p.metadata)
  return out
}
const flags = id => metas(id).filter(m => m.key === 'flags').map(m => m.value.riding === true)
const lastOf = (id, key) => { const m = metas(id).filter(m => m.key === key); return m.length ? m[m.length - 1].value : undefined }
const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
const links = () => (got.set_entity_link || []).map(p => p.link)
const linked = (v, r, t) => links().some(l => BigInt(l.ridden_entity_id) === v && BigInt(l.rider_entity_id) === r && l.type === t)
const near = (a, b) => Math.abs(a - b) < 1e-3
const started = Date.now()
let secondCow = 0
const timer = setInterval(() => {
  if (!secondCow && all('minecraft:cow').length >= 2) secondCow = Date.now()
  if (!((secondCow && Date.now() - secondCow > 5000) || Date.now() - started > 100000)) return
  clearInterval(timer)
  const [cow] = all('minecraft:cow'), [pig] = all('minecraft:pig'), [chicken] = all('minecraft:chicken'), [zombie] = all('minecraft:zombie')
  const pigSeat = lastOf(pig, 'rider_seat_position') || {}, zSeat = lastOf(zombie, 'rider_seat_position') || {}
  const zFlags = flags(zombie)
  const checks = [
    ['a cow, a pig, a chicken and a zombie appear', cow !== undefined && pig !== undefined && chicken !== undefined && zombie !== undefined, [cow, pig, chicken, zombie]],
    ['the pig is seated on the cow (link type 1)', linked(cow, pig, 1), links()],
    ['at the cow seat (rider_seat_position y 1.36875)', near(pigSeat.y, 1.36875) && near(pigSeat.x, 0) && near(pigSeat.z, 0), pigSeat],
    ['the pig has the riding flag', flags(pig).includes(true), flags(pig)],
    ['the zombie rides the chicken (link type 1)', linked(chicken, zombie, 1), null],
    ['0.5125 up and 0.1 back on the chicken', near(zSeat.y, 0.5125) && near(zSeat.z, -0.1), zSeat],
    ['the zombie stops riding when the chicken is gone', zFlags.includes(true) && zFlags[zFlags.length - 1] === false, zFlags],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
