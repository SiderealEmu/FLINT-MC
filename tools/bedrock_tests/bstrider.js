// Striders on a Bedrock client: run it while tools/strider_bot.py (Java) lets a cold strider
// walk into lava, saddles it, rides it and feeds it, summons a strider with a zombified
// piglin on it and one with a baby, and saddles and rides a pig. Checks the actor types, the
// shivering of a cold strider and its end in lava (as Geyser shows it: the shaking flag,
// which minecraft-data calls vibrating, and breathing), the saddled flag, the saddle and
// eating sounds, the riders' links, and decoding.
// usage: node bstrider.js <port>   (start it about 5 seconds before strider_bot.py; it stops
// 4 seconds after the armour stand that ends the Java test appears, or after 170 seconds)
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
const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
const soundsOf = type => (got.level_sound_event || []).filter(p => p.entity_type === type).map(p => String(p.sound_id))
const links = () => (got.set_entity_link || []).map(p => p.link)
const linked = (v, r, t) => links().some(l => BigInt(l.ridden_entity_id) === v && BigInt(l.rider_entity_id) === r && l.type === t)
const ridden = (v, t) => links().some(l => BigInt(l.ridden_entity_id) === v && l.type === t)
const thenOff = f => f.includes(true) && f.lastIndexOf(false) > f.indexOf(true)
const started = Date.now()
let end = 0
const timer = setInterval(() => {
  if (!end && all('minecraft:armor_stand').length >= 1) end = Date.now()
  if (!((end && Date.now() - end > 4000) || Date.now() - started > 170000)) return
  clearInterval(timer)
  const striders = all('minecraft:strider'), piglins = all('minecraft:zombie_pigman'), pigs = all('minecraft:pig')
  const first = striders[0]
  const shaking = flagValues(first, 'vibrating'), breathing = flagValues(first, 'breathing'), saddled = flagValues(first, 'saddled')
  const checks = [
    ['striders appear (AddActor)', striders.length >= 4, striders.length],
    ['a cold strider shivers, and stops in the lava', thenOff(shaking), [shaking.filter(v => v).length, shaking.length]],
    ['it holds its breath while cold', breathing.includes(false) && breathing.indexOf(true, breathing.indexOf(false)) > 0, [breathing.filter(v => v).length, breathing.length]],
    ['fire immune', flagValues(first, 'fire_immune').every(v => v), null],
    ['it is saddled after a saddle is used on it', saddled.includes(true) && saddled[0] === false, [saddled.filter(v => v).length, saddled.length]],
    ['the saddle and eating sounds', soundsOf('minecraft:strider').includes('saddle') && soundsOf('minecraft:strider').includes('eat'), [...new Set(soundsOf('minecraft:strider'))]],
    ['the Java player rides it, then gets off (links 1 and 0)', ridden(first, 1) && ridden(first, 0), links().filter(l => BigInt(l.ridden_entity_id) === first).map(l => l.type)],
    ['a zombified piglin rides a strider', piglins.length >= 1 && striders.some(s => linked(s, piglins[0], 1)), piglins.length],
    ['a baby strider rides a strider', striders.some(s => striders.some(r => r !== s && linked(s, r, 1))), null],
    ['a pig is saddled and ridden', pigs.length >= 1 && flagValues(pigs[0], 'saddled').includes(true) && ridden(pigs[0], 1) && soundsOf('minecraft:pig').includes('saddle'), [...new Set(soundsOf('minecraft:pig'))]],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
