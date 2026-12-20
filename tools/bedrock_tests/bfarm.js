// Farm animals on a Bedrock client: run it while tools/farm_bot.py (Java) breeds two cows,
// milks one, shears and dyes sheep and tempts a pig near spawn. Checks love hearts, the
// baby flag on the calf, the sheared flag and red wool, milk and shear sounds, and that
// the pig walks towards the Java player.
// usage: node bfarm.js <port>   (start it about 5 seconds before farm_bot.py; it runs 45 seconds)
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
// Every metadata entry an actor got, oldest first: from AddActor, then SetActorData.
function metas(id) {
  const out = []
  for (const p of got.add_entity || []) if (rid(p) === id) out.push(...p.metadata)
  for (const p of got.set_entity_data || []) if (rid(p) === id) out.push(...p.metadata)
  return out
}
const flag = (id, name) => metas(id).some(m => m.key === 'flags' && m.value && m.value[name] === true)
const lastOf = (id, key) => { const m = metas(id).filter(m => m.key === key); return m.length ? m[m.length - 1].value : undefined }
setTimeout(() => {
  const home = sg ? sg.player_position : { x: 0, z: 0 }
  const near = p => (p.position.x - home.x) ** 2 + (p.position.z - home.z) ** 2 < 24 * 24
  const of = type => (got.add_entity || []).filter(p => p.entity_type === type && near(p)).map(rid)
  const cows = of('minecraft:cow'), sheep = of('minecraft:sheep'), pigs = of('minecraft:pig')
  const love = (got.entity_event || []).filter(p => p.event_id === 'love_particles').map(p => big(rid(p)))
  const babies = cows.filter(id => flag(id, 'baby'))
  const sheared = sheep.filter(id => flag(id, 'sheared'))
  const colours = sheep.map(id => lastOf(id, 'color'))
  const sounds = (got.level_sound_event || []).map(p => p.sound_id)
  const pig = pigs[pigs.length - 1]
  const pigMoves = (got.move_entity || []).filter(p => pig !== undefined && rid(p) === pig)
  const checks = [
    ['three cows (two parents and a calf)', cows.length >= 3, cows.map(big)],
    ['love hearts (actor event love_particles)', love.length >= 2, love],
    ['the calf has the baby flag', babies.length >= 1, babies.map(big)],
    ['milk sound', sounds.includes('milk'), sounds.filter(s => s !== 'ambient')],
    ['two sheep', sheep.length >= 2, sheep.map(big)],
    ['a sheared sheep', sheared.length >= 1, sheared.map(big)],
    ['shear sound', sounds.includes('shear'), null],
    ['a red sheep (colour 14)', colours.includes(14), colours],
    ['the pig walks (MoveActorAbsolute)', pigMoves.length >= 5, pigMoves.length],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 45000)
