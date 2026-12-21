// Zoglins and hoglins on a Bedrock client: run it while tools/hoglin_bot.py (Java) lets a
// zoglin kill a pig and toss the Java player, summons a baby zoglin, lets a hoglin turn into
// a zoglin, lets hoglins charge the player, keeps one off with a warped fungus and breeds
// two. Checks the actor types, the attack animation (as Geyser shows it: an arm swing, with
// the mob always targeting itself), the sounds, the baby zoglin's flag and size, the shaking
// of a hoglin about to turn, the hearts and the baby hoglin, and decoding.
// usage: node bhoglin.js <port>   (start it about 5 seconds before hoglin_bot.py; it stops
// 4 seconds after the armour stand that ends the Java test appears, or after 230 seconds)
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
const meta = (id, key) => metas(id).filter(m => m.key === key).map(m => m.value)
const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
const soundsOf = type => [...new Set((got.level_sound_event || []).filter(p => p.entity_type === type).map(p => String(p.sound_id)))]
const eventsOf = id => (got.entity_event || []).filter(p => rid(p) === id).map(p => p.event_id)
const started = Date.now()
let end = 0
const timer = setInterval(() => {
  if (!end && all('minecraft:armor_stand').length >= 1) end = Date.now()
  if (!((end && Date.now() - end > 4000) || Date.now() - started > 230000)) return
  clearInterval(timer)
  const zoglins = all('minecraft:zoglin'), hoglins = all('minecraft:hoglin')
  const zs = soundsOf('minecraft:zoglin'), hs = soundsOf('minecraft:hoglin')
  const babyZoglin = zoglins.find(z => flagValues(z, 'baby').includes(true))
  // Only the hoglins not immune to it shake: the one that turned, and the baby born at the end.
  const shakers = hoglins.filter(h => flagValues(h, 'vibrating').includes(true))
  const still = hoglins.filter(h => flagValues(h, 'vibrating').length && !flagValues(h, 'vibrating').includes(true))
  const lovers = hoglins.filter(h => eventsOf(h).includes('love_particles'))
  const babyHoglins = hoglins.filter(h => flagValues(h, 'baby').includes(true))
  const selfTarget = id => meta(id, 'target_eid').some(v => BigInt(v) === id)
  const checks = [
    ['zoglins and hoglins appear (AddActor)', zoglins.length >= 4 && hoglins.length >= 7, [zoglins.length, hoglins.length]],
    ['a zoglin swings at its prey', zoglins.some(z => eventsOf(z).includes('arm_swing')), [...new Set(zoglins.flatMap(eventsOf))]],
    ['the zoglin angry and attack sounds', zs.includes('angry') && zs.includes('attack'), zs],
    ['zoglins and hoglins always target themselves (or Bedrock shows no attack)', zoglins.every(selfTarget) && hoglins.every(selfTarget), null],
    ['zoglins are fire immune', zoglins.every(z => flagValues(z, 'fire_immune').every(v => v)), null],
    ['a baby zoglin is a baby, 0.55 of the size', babyZoglin !== undefined && meta(babyZoglin, 'scale').some(v => Math.abs(v - 0.55) < 1e-3), babyZoglin === undefined ? null : meta(babyZoglin, 'scale')],
    ['a hoglin about to turn into a zoglin shakes; immune ones do not', shakers.length >= 1 && shakers.length <= 2 && still.length >= 5, [shakers.length, still.length]],
    ['the sound of it turning', hs.includes('converted_to_zombified'), hs],
    ['hoglins swing at the player, with their angry and attack sounds', hoglins.filter(h => eventsOf(h).includes('arm_swing')).length >= 2 && hs.includes('angry') && hs.includes('attack'), hs],
    ['fed hoglins show hearts', lovers.length >= 2, lovers.length],
    ['their baby is a baby hoglin', babyHoglins.length === 1, babyHoglins.length],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
