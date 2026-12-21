// Blazes and ghasts on a Bedrock client: run it while tools/nether_bot.py (Java) has a blaze
// shoot at the Java player, puts it in water, lets a ghast spit a fireball and punches one
// back at a ghast. Checks the actor types, the burning flag of a charged blaze (as Geyser
// shows it), the ghast's charge amount, the shot and cry level events, and decoding.
// usage: node bnether.js <port>   (start it about 5 seconds before nether_bot.py; it stops 6
// seconds after the second large fireball appears, or after 170 seconds)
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
const keyValues = (id, key) => metas(id).filter(m => m.key === key).map(m => m.value)
const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
const gone = id => (got.remove_entity || []).some(p => BigInt(p.entity_id_self) === id)
const events = name => (got.level_event || []).filter(p => p.event === name).length
const soundsOf = type => (got.level_sound_event || []).filter(p => p.entity_type === type).map(p => String(p.sound_id))
const started = Date.now()
let second = 0
const timer = setInterval(() => {
  if (!second && all('minecraft:fireball').length >= 2) second = Date.now()
  if (!((second && Date.now() - second > 6000) || Date.now() - started > 170000)) return
  clearInterval(timer)
  const blazes = all('minecraft:blaze'), ghasts = all('minecraft:ghast')
  const fire = blazes.map(k => flagValues(k, 'onfire'))
  const charge = ghasts.map(k => keyValues(k, 'charge_amount'))
  const checks = [
    ['a blaze appears (AddActor)', blazes.length >= 1, blazes.length],
    ['it burns while charged, then stops', fire.some(f => f.includes(true) && f.lastIndexOf(false) > f.indexOf(true)), fire.map(f => [f.filter(v => v).length, f.length])],
    ['three small fireballs with the shot event', all('minecraft:small_fireball').length >= 3 && events('sound_blaze_shoot') >= 3, [all('minecraft:small_fireball').length, events('sound_blaze_shoot')]],
    ['water hurts the blaze (hurt sound)', soundsOf('minecraft:blaze').includes('hurt'), [...new Set(soundsOf('minecraft:blaze'))]],
    ['ghasts appear (AddActor)', ghasts.length >= 2, ghasts.length],
    ['a ghast charges (charge amount 1, then 0)', charge.some(v => v.includes(1) && v.lastIndexOf(0) > v.indexOf(1)), charge.map(v => v.slice(0, 8))],
    ['it cries and shoots (level events)', events('sound_ghast') >= 1 && events('sound_ghast_shoot') >= 1, [events('sound_ghast'), events('sound_ghast_shoot')]],
    ['large fireballs appear', all('minecraft:fireball').length >= 2, all('minecraft:fireball').length],
    ['the ghast hit by its fireball dies', soundsOf('minecraft:ghast').includes('death') && ghasts.some(gone), [...new Set(soundsOf('minecraft:ghast'))]],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
