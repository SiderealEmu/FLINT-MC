// Mobs on a Bedrock client: run it while tools/mob_bot.py (Java) spawns a pig near spawn,
// lets it wander, and kills it. Checks the pig appears (AddActor with metadata), moves,
// makes sounds by actor identifier, gets hurt and dies (actor events), and goes away.
// usage: node bmob.js <port>   (start it just before mob_bot.py; it runs 30 seconds)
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
setTimeout(() => {
  // The pig the Java bot hatched near spawn (natural spawning may add others further out).
  const home = sg ? sg.player_position : { x: 0, z: 0 }
  const far = p => (p.position.x - home.x) ** 2 + (p.position.z - home.z) ** 2
  const pigs = (got.add_entity || []).filter(p => p.entity_type === 'minecraft:pig' && far(p) < 16 * 16)
  const pig = pigs.length ? pigs[pigs.length - 1] : null
  const rid = pig && BigInt(pig.runtime_id)
  const mine = (list) => (list || []).filter(p => rid !== null && BigInt(p.runtime_entity_id ?? p.runtime_id ?? -1) === rid)
  const meta = pig ? pig.metadata.map(m => m.key) : []
  const moves = mine(got.move_entity)
  const events = mine(got.entity_event).map(p => p.event_id)
  const sounds = (got.level_sound_event || []).filter(p => p.entity_type === 'minecraft:pig').map(p => p.sound_id)
  const steps = (got.level_sound_event || []).filter(p => p.entity_type === 'minecraft:pig' && p.sound_id === 'step' && p.extra_data !== -1).map(p => p.extra_data)
  const removed = (got.remove_entity || []).some(p => rid !== null && BigInt(p.entity_id_self) === rid)
  const health = pig && pig.attributes.find(a => a.name === 'minecraft:health')
  const checks = [
    ['pig appears (AddActor)', !!pig, pig && { id: pig.runtime_id, pos: pig.position }],
    ['metadata has flags, size and scale', meta.includes('flags') && meta.includes('boundingbox_width') && meta.includes('scale'), meta],
    ['health attribute 10/10', health && health.value === 10 && health.max === 10, health],
    ['pig moves (MoveActorAbsolute)', moves.length >= 3, moves.length],
    ['pig sounds by identifier', sounds.includes('ambient') || sounds.includes('death'), sounds],
    ['pig steps (step with the block it walks on)', steps.length >= 2, steps.slice(0, 3)],
    ['hurt and death events', events.includes('hurt_animation') && events.includes('death_animation'), events],
    ['pig removed', removed, removed],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 30000)
