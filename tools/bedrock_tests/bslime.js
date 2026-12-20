// Slimes and magma cubes on a Bedrock client: run it while tools/slime_bot.py (Java) summons
// a size-4 slime that hops and splits, kills tiny slimes and summons a magma cube. Checks the
// actor types, the scale (size + 0.1, as Geyser shows cubes), the hop sounds and decoding.
// usage: node bslime.js <port>   (start it about 5 seconds before slime_bot.py; it stops 3
// seconds after the magma cube appears, or after 150 seconds)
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
const scaleOf = p => { const m = (p.metadata || []).find(m => m.key === 'scale'); return m ? Math.round(m.value * 100) / 100 : null }
const all = type => (got.add_entity || []).filter(p => p.entity_type === type)
const started = Date.now()
let magma = 0
const timer = setInterval(() => {
  if (!magma && all('minecraft:magma_cube').length >= 1) magma = Date.now()
  if (!((magma && Date.now() - magma > 3000) || Date.now() - started > 150000)) return
  clearInterval(timer)
  const slimes = all('minecraft:slime')
  const scales = slimes.map(scaleOf)
  const sounds = (got.level_sound_event || []).map(p => String(p.sound_id))
  const checks = [
    ['slimes appear (AddActor)', slimes.length >= 3, slimes.length],
    ['the size-4 slime is scaled 4.1', scales.includes(4.1), scales],
    ['its halves are scaled 2.1 and tiny ones 1.1', scales.includes(2.1) && scales.includes(1.1), null],
    ['hops sound (jump, squish.big)', sounds.includes('jump') && sounds.includes('squish.big'), sounds.filter(s => ['jump', 'squish.big', 'squish.small', 'attack'].includes(s)).slice(0, 8)],
    ['a magma cube appears, scaled 2.1', all('minecraft:magma_cube').some(p => scaleOf(p) === 2.1), all('minecraft:magma_cube').map(scaleOf)],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
