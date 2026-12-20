// Creepers on a Bedrock client: run it while tools/creeper_bot.py (Java) lets a creeper
// blow up beside the Java player, lights one with flint and steel and charges one with
// lightning. Checks the actor type, the ignited flag Geyser shows while a creeper swells,
// the powered flag of a charged creeper, the fuse sound, the explosion and decoding.
// usage: node bcreeper.js <port>   (start it about 5 seconds before creeper_bot.py; it stops
// 8 seconds after the fourth creeper appears, or after 120 seconds)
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
const flagValues = (id, name) => metas(id).filter(m => m.key === 'flags' && m.value).map(m => m.value[name] === true)
const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
const gone = id => (got.remove_entity || []).some(p => BigInt(p.entity_id_self) === id)
const started = Date.now()
let fourth = 0
const timer = setInterval(() => {
  if (!fourth && all('minecraft:creeper').length >= 4) fourth = Date.now()
  if (!((fourth && Date.now() - fourth > 8000) || Date.now() - started > 120000)) return
  clearInterval(timer)
  const creepers = all('minecraft:creeper')
  const sounds = (got.level_sound_event || []).map(p => p.sound_id)
  const checks = [
    ['four creepers appear (AddActor)', creepers.length === 4, creepers.length],
    ['a swelling creeper shows as ignited', creepers.some(k => flagValues(k, 'ignited').includes(true)), creepers.map(k => flagValues(k, 'ignited'))],
    ['a charged creeper shows as powered', creepers.some(k => flagValues(k, 'powered').includes(true)), null],
    ['the fuse hisses', sounds.includes('fuse'), sounds.filter(s => ['fuse', 'ignite', 'explode'].includes(String(s)))],
    ['the exploded creepers are removed', creepers.filter(gone).length >= 3, creepers.map(k => gone(k))],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
