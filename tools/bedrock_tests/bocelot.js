// Ocelots on a Bedrock client: run it while tools/ocelot_bot.py (Java) wins an ocelot's
// trust with cod, has it hunt a chicken and scares a wild ocelot off. Checks the feeding
// actor events (smoke, then hearts), the trusting flag, the sneaking flag while it stalks,
// the wild ocelot sprinting away, the chicken's hurt events and decoding.
// usage: node bocelot.js <port>   (start it about 5 seconds before ocelot_bot.py; it stops
// 3 seconds after the wild ocelot sprints, which is the Java test's last step, or after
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
// Flags 64 and up come in flags_extended as bit (flag - 64). minecraft-data's names for
// them are one off (its first name, "sneezing", is really bit 1), so trusting (66, bit 2)
// shows up named "rolling".
const flag2 = (id, name) => metas(id).some(m => m.key === 'flags_extended' && m.value && m.value[name] === true)
const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
const started = Date.now()
let sprintSeen = 0
const timer = setInterval(() => {
  const w2 = all('minecraft:ocelot')[1]
  if (!sprintSeen && w2 !== undefined && flag(w2, 'sprinting')) sprintSeen = Date.now()
  if (!((sprintSeen && Date.now() - sprintSeen > 3000) || Date.now() - started > 150000)) return
  clearInterval(timer)
  const ocelots = all('minecraft:ocelot')
  const [o, w] = ocelots
  const events = (got.entity_event || []).filter(p => o !== undefined && rid(p) === o).map(p => p.event_id)
  const hens = all('minecraft:chicken')
  const henHurt = (got.entity_event || []).filter(p => hens.includes(rid(p)) && p.event_id === 'hurt_animation').length
  const checks = [
    ['two ocelots appear (AddActor)', ocelots.length >= 2, ocelots.map(big)],
    ['feeding events (smoke, then hearts)', events.includes('tame_success'), events],
    ['trusting flag (66)', o !== undefined && flag2(o, 'rolling'), null],
    ['sneaks while stalking', o !== undefined && flag(o, 'sneaking'), null],
    ['the wild ocelot sprints away', w !== undefined && flag(w, 'sprinting'), null],
    ['the chicken gets hurt', henHurt >= 1, henHurt],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
