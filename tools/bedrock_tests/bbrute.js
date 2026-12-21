// Piglin brutes on a Bedrock client: run it while tools/piglin_brute_bot.py (Java) lets a
// brute attack the Java player, kill a wither skeleton and turn into a zombified piglin,
// has a brute walk home through a door and another come through it to attack. Checks the
// actor type, the golden axe in its hand, what Bedrock needs for the melee attack
// animation (as Geyser shows it: variant 1, and the mob targeting itself while it is
// aggressive), the arm swings, the sounds, the shaking of a brute about to turn, the
// zombified piglin, the door swinging open and shut, and decoding.
// usage: node bbrute.js <port>   (start it about 5 seconds before piglin_brute_bot.py; it
// stops 4 seconds after the armour stand that ends the Java test appears, or after 170 s)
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
const all = type => [...new Set((got.add_entity || []).filter(p => p.entity_type === type).map(rid))]
const soundsOf = type => [...new Set((got.level_sound_event || []).filter(p => p.entity_type === type).map(p => String(p.sound_id)))]
const swingsOf = id => (got.animate || []).filter(p => rid(p) === id && p.action_id === 'swing_arm').length
const heldBy = id => (got.mob_equipment || []).filter(p => rid(p) === id && p.item && p.item.network_id).map(p => p.item.network_id)
const started = Date.now()
let end = 0
const timer = setInterval(() => {
  if (!end && all('minecraft:armor_stand').length >= 1) end = Date.now()
  if (!((end && Date.now() - end > 4000) || Date.now() - started > 170000)) return
  clearInterval(timer)
  const brutes = all('minecraft:piglin_brute'), zombified = all('minecraft:zombie_pigman')
  const bs = soundsOf('minecraft:piglin_brute')
  const targets = id => meta(id, 'target_eid').map(v => BigInt(v))
  const fought = brutes.filter(b => targets(b).some(v => v === b))
  const calmed = fought.filter(b => targets(b).some(v => v === 0n))
  // The brute that turns shakes to the end; the others never do, or stop when the Java
  // test makes them immune.
  const lastShake = b => flagValues(b, 'vibrating').slice(-1)[0]
  const shakers = brutes.filter(b => lastShake(b) === true)
  const still = brutes.filter(b => lastShake(b) === false)
  const axes = brutes.filter(b => heldBy(b).length > 0)
  // A door swinging open and shut: a block that changed to something else and back.
  const changes = {}
  for (const p of got.update_block || []) {
    const k = `${p.position.x},${p.position.y},${p.position.z}`
    const seq = changes[k] = changes[k] || []
    if (seq[seq.length - 1] !== p.block_runtime_id) seq.push(p.block_runtime_id)
  }
  const swung = Object.values(changes).filter(s => s.some((v, i) => i >= 2 && s[i - 2] === v)).length
  const checks = [
    ['piglin brutes appear (AddActor)', brutes.length >= 5, brutes.length],
    ['they hold a golden axe', axes.length >= 3, [axes.length, [...new Set(brutes.flatMap(heldBy))]]],
    ['variant 1 (Bedrock: a piglin that fights with what it holds)', brutes.every(b => meta(b, 'variant').some(v => v === 1)), brutes.map(b => meta(b, 'variant'))],
    ['a brute that fights targets itself (or Bedrock shows no attack)', fought.length >= 3, fought.length],
    ['and has no target once it is calm', calmed.length >= 1, calmed.length],
    ['brutes swing their arm at their prey', brutes.filter(b => swingsOf(b) > 0).length >= 3, brutes.map(swingsOf)],
    ['the angry sound', bs.includes('angry'), bs],
    ['a brute about to turn into a zombified piglin shakes; immune ones do not', shakers.length === 1 && still.length >= 4, [shakers.length, still.length]],
    ['the sound of it turning', bs.includes('converted_to_zombified'), bs],
    ['the zombified piglin appears, holding the axe', zombified.length === 1 && heldBy(zombified[0]).length > 0, [zombified.length, zombified.flatMap(heldBy)]],
    ['a door swings open and shut', swung >= 1, swung],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
