// Skeletons on a Bedrock client: run it while tools/skeleton_bot.py (Java) lets a skeleton
// and a stray shoot the Java player, turns a skeleton into a stray in powder snow and lets
// a wither skeleton hit. Checks the actor types, that an aggressive skeleton targets itself
// and aims (facing_target_to_range_attack) as Geyser shows it, arrows, the shaking flag
// while converting, the conversion sound and decoding.
// usage: node bskeleton.js <port>   (start it about 5 seconds before skeleton_bot.py; it
// stops 8 seconds after the wither skeleton appears, or after 150 seconds)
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
// Flags 64 and up come in flags_extended as bit (flag - 64), and minecraft-data's names for
// them are one off (see bocelot.js): facing_target_to_range_attack (88, bit 24) shows up
// named "hidden_when_invisible".
const aims = id => metas(id).some(m => m.key === 'flags_extended' && m.value && m.value.hidden_when_invisible === true)
const targets = id => metas(id).filter(m => m.key === 'target_eid').map(m => BigInt(m.value))
const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
const started = Date.now()
let witherSeen = 0
const timer = setInterval(() => {
  if (!witherSeen && all('minecraft:wither_skeleton').length) witherSeen = Date.now()
  if (!((witherSeen && Date.now() - witherSeen > 8000) || Date.now() - started > 150000)) return
  clearInterval(timer)
  const skeletons = all('minecraft:skeleton'), strays = all('minecraft:stray')
  const aiming = skeletons.filter(s => targets(s).includes(s) && aims(s))
  const sounds = (got.level_sound_event || []).map(p => p.sound_id)
  const checks = [
    ['skeletons, strays and a wither skeleton appear (AddActor)', skeletons.length >= 2 && strays.length >= 2 && all('minecraft:wither_skeleton').length === 1, [skeletons.length, strays.length]],
    ['an aggressive skeleton targets itself and aims its bow', aiming.length >= 1, skeletons.map(s => [targets(s).map(big), aims(s)])],
    ['and calms down after (target 0)', skeletons.some(s => targets(s).includes(0n)), null],
    ['arrows fly (AddActor arrow)', all('minecraft:arrow').length >= 1, all('minecraft:arrow').length],
    ['a converting skeleton shakes', skeletons.some(s => flag(s, 'vibrating')), null],
    ['the conversion sound', sounds.includes('convert_to_stray'), sounds.filter(s => String(s).startsWith('convert'))],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
