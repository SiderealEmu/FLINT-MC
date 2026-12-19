// Bedrock watcher for a mixed Java + Bedrock run: stays connected while tools/survival_bot.py
// drives two Java players, and checks it sees what they do with no decode errors.
// usage: node bwatch.js <port> <stay seconds>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const stay = +(process.argv[3] || 40) * 1000
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Watcher', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}, log = []
c.on('packet', (des) => {
  const n = des.data.name, p = des.data.params
  ;(got[n] = got[n] || []).push(p)
})
c.on('error', e => { log.push('ERR ' + (e && e.message)) })
c.on('kick', e => log.push('KICK ' + short(e)))
let tick = 0n, pos = null
c.on('start_game', p => { pos = p.player_position })
c.on('spawn', () => {
  c.queue('set_local_player_as_initialized', { runtime_entity_id: 1n })
  setInterval(() => {
    if (!pos) return
    c.queue('player_auth_input', {
      pitch: 0, yaw: 0, position: pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
      input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
      interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
      analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
    })
  }, 50)
})
setTimeout(() => {
  const players = (got.add_player || []).map(p => p.username)
  const ev = (got.entity_event || []).map(p => p.event_id)
  const lev = (got.level_event || []).map(p => p.event)
  const checks = [
    ['sees both Java players', players.includes('Miner') && players.includes('Fighter'), players],
    ['sees item entities', (got.add_item_entity || []).length > 0, (got.add_item_entity || []).length],
    ['sees pickups', (got.take_item_entity || []).length > 0, (got.take_item_entity || []).length],
    ['sees block breaks', lev.includes('particle_destroy'), [...new Set(lev)]],
    ['sees held items', (got.mob_equipment || []).length > 0, (got.mob_equipment || []).length],
    ['sees hurt', ev.includes('hurt_animation'), [...new Set(ev)]],
    ['sees a death', ev.includes('death_animation'), ''],
    ['sees block updates', (got.update_block || []).length > 0, (got.update_block || []).length],
    ['no decode errors or kicks', !log.length, log.join('; ')],
  ]
  let ok = 0
  for (const [n, pass, d] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + '  ' + short(d)); if (pass) ok++ }
  console.log(`${ok}/${checks.length} passed`)
  console.log('packets', short(Object.fromEntries(Object.entries(got).map(([k, v]) => [k, v.length]))))
  c.disconnect()
  setTimeout(() => process.exit(0), 300)
}, stay)
