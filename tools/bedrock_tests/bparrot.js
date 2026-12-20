// Parrots on a Bedrock client: run it while tools/parrot_bot.py (Java) has a parrot fly up a
// tree, tames it with seeds, sits it down and kills a second parrot with a cookie. Checks the
// variant, the wing flap sounds, the taming actor events, the tamed and sitting flags, the
// second parrot's death and decoding.
// usage: node bparrot.js <port>   (start it about 6 seconds before parrot_bot.py; it stops
// 3 seconds after the second parrot dies, which is the Java test's last step, or after
// 150 seconds)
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
let deathSeen = 0
const timer = setInterval(() => {
  const second = all('minecraft:parrot')[1]
  const died = id => (got.entity_event || []).some(p => rid(p) === id && p.event_id === 'death_animation')
  if (!deathSeen && second !== undefined && died(second)) deathSeen = Date.now()
  if (!((deathSeen && Date.now() - deathSeen > 3000) || Date.now() - started > 150000)) return
  clearInterval(timer)
  const parrots = all('minecraft:parrot')
  const [p, o] = parrots
  const events = (got.entity_event || []).filter(e => p !== undefined && rid(e) === p).map(e => e.event_id)
  const variant = p === undefined ? undefined : lastOf(p, 'variant')
  const sounds = (got.level_sound_event || []).filter(e => e.entity_type === 'minecraft:parrot').map(e => e.sound_id)
  const checks = [
    ['two parrots appear (AddActor)', parrots.length >= 2, parrots.map(big)],
    ['the parrot has a variant (0..4)', typeof variant === 'number' && variant >= 0 && variant <= 4, variant],
    ['wing flaps (flap sound)', sounds.includes('flap'), [...new Set(sounds)]],
    ['taming events (smoke, then hearts)', events.includes('tame_success'), [...new Set(events)]],
    ['tamed and sitting flags', p !== undefined && flag(p, 'tamed') && flag(p, 'sitting'), null],
    ['a cookie kills the second parrot', o !== undefined && died(o), null],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
