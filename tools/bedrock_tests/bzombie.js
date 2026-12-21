// Zombies on a Bedrock client: run it while tools/zombie_bot.py (Java) burns a zombie in
// daylight, summons a baby zombie, lets a zombie and a husk hit the Java player, and has
// zombies turn into a drowned and a frostbite (and a husk into a zombie). Checks the actor
// types, the burning and baby flags, the baby scale, the shaking flag while converting, the
// conversion sounds and decoding.
// usage: node bzombie.js <port>   (start it about 5 seconds before zombie_bot.py; it stops
// 8 seconds after the frostbite appears, or after 150 seconds)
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
const flag = (id, name) => metas(id).some(m => m.key === 'flags' && m.value && m.value[name] === true)
const lastOf = (id, key) => { const m = metas(id).filter(m => m.key === key); return m.length ? m[m.length - 1].value : undefined }
const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
const started = Date.now()
let frostSeen = 0
const timer = setInterval(() => {
  if (!frostSeen && all('minecraft:frostbite').length) frostSeen = Date.now()
  if (!((frostSeen && Date.now() - frostSeen > 8000) || Date.now() - started > 150000)) return
  clearInterval(timer)
  const zombies = all('minecraft:zombie'), husks = all('minecraft:husk')
  const babies = zombies.filter(z => flag(z, 'baby'))
  const sounds = (got.level_sound_event || []).map(p => p.sound_id)
  const checks = [
    ['zombies and husks appear (AddActor)', zombies.length >= 4 && husks.length >= 2, [zombies.length, husks.length]],
    ['a zombie burns in daylight', zombies.some(z => flag(z, 'onfire')), null],
    ['husks never burn', !husks.some(h => flag(h, 'onfire')), null],
    ['a baby zombie (baby flag, scale 0.55)', babies.length >= 1 && Math.abs(lastOf(babies[0], 'scale') - 0.55) < 1e-3, babies.map(b => lastOf(b, 'scale'))],
    ['converting zombies shake', zombies.filter(z => flag(z, 'vibrating')).length >= 2 && husks.some(h => flag(h, 'vibrating')), null],
    ['a drowned and a frostbite appear', all('minecraft:drowned').length === 1 && all('minecraft:frostbite').length === 1, null],
    ['conversion sounds', ['convert_to_drowned', 'convert_to_frostbite', 'mob.husk.convert_to_zombie'].every(s => sounds.includes(s)), sounds.filter(s => s.includes('convert'))],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
