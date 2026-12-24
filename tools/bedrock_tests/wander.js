// wander.js <port> <count>: Bedrock players that wander about for ever, and come back when they are sent away.
process.chdir(__dirname)
const bedrock = require('bedrock-protocol')
const [port, count] = [+process.argv[2], +process.argv[3]]
let joined = 0, ended = 0
const why = {}
function bot(name) {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70', connectTimeout: 20000 })
  let tick = 0n, a = Math.random() * 6.3, over = false, timer
  const again = e => { if (over) return; over = true; ended++; why[e] = (why[e] || 0) + 1; clearInterval(timer); try { c.close() } catch {} setTimeout(() => bot(name), 3000) }
  c.on('error', e => again('error ' + (e && e.message)))
  c.on('kick', e => again('kick ' + JSON.stringify(e).slice(0, 100)))
  c.on('close', () => again('closed'))
  c.on('start_game', p => { c.pos = p.player_position; c.rid = BigInt(p.runtime_entity_id) })
  c.on('move_player', p => { if (BigInt(p.runtime_id) === c.rid) c.pos = p.position })
  c.on('respawn', p => { if (p.state === 0) c.queue('respawn', { position: c.pos, state: 2, runtime_entity_id: c.rid }) })
  c.on('correct_player_move_prediction', p => { c.pos = p.position })
  c.on('change_dimension', p => {
    c.pos = { ...p.position, y: p.position.y + 1.62 }
    c.queue('player_action', { runtime_entity_id: c.rid, action: 'dimension_change_ack', position: { x: 0, y: 0, z: 0 }, result_position: { x: 0, y: 0, z: 0 }, face: 0 })
  })
  c.once('spawn', () => {
    joined++
    c.queue('set_local_player_as_initialized', { runtime_entity_id: c.rid })
    timer = setInterval(() => {
      if (Math.random() < 0.01) a += Math.random() * 2 - 1
      const d = { x: Math.cos(a) * 0.4, y: 0, z: Math.sin(a) * 0.4 }
      c.pos = { x: c.pos.x + d.x, y: c.pos.y, z: c.pos.z + d.z }
      try {
        c.queue('player_auth_input', {
          pitch: 0, yaw: 0, position: c.pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
          input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
          interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: d, analogue_move_vector: { x: 0, z: 0 },
          camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
        })
      } catch (e) { again('send ' + e.message) }
    }, 50)
  })
}
for (let i = 0; i < count; i++) setTimeout(() => bot('bed_' + i), i * 1500)
setInterval(() => console.log(new Date().toISOString(), 'joined', joined, 'ended', ended, JSON.stringify(why)), 60000)
process.on('uncaughtException', e => console.log('uncaught', e && e.message))
