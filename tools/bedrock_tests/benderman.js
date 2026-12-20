// Endermen on a Bedrock client: run it while tools/enderman_bot.py (Java) stares an enderman
// into anger, makes one dodge an arrow, kills one carrying grass and summons an endermite.
// Checks the actor types, the angry flag of an enderman with a target, the stare and
// teleport sounds, the carried block held in the enderman's hand, and decoding.
// usage: node benderman.js <port>   (start it about 5 seconds before enderman_bot.py; it
// stops 3 seconds after the endermite appears, or after 150 seconds)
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
const started = Date.now()
let mite = 0
const timer = setInterval(() => {
  if (!mite && all('minecraft:endermite').length >= 1) mite = Date.now()
  if (!((mite && Date.now() - mite > 3000) || Date.now() - started > 150000)) return
  clearInterval(timer)
  const endermen = all('minecraft:enderman')
  const sounds = (got.level_sound_event || []).map(p => p.sound_id)
  const reg = got.item_registry && got.item_registry[0]
  const ids = {}
  for (const e of (reg && reg.itemstates) || []) ids[e.name] = e.runtime_id
  const held = (got.mob_equipment || []).filter(p => endermen.includes(rid(p)) && p.item.network_id).map(p => p.item.network_id)
  const checks = [
    ['four endermen appear (AddActor; natural spawns may add more)', new Set(endermen).size >= 4, [new Set(endermen).size, endermen.length]],
    ['an enderman with a target shows as angry', endermen.some(k => flagValues(k, 'angry').includes(true)), endermen.map(k => flagValues(k, 'angry'))],
    ['the stare sound plays', sounds.includes('stare'), sounds.filter(s => ['stare', 'mad', 'teleport'].includes(String(s)))],
    ['a teleport plays its sound', sounds.includes('teleport'), null],
    ['the carried grass is in its hand (MobEquipment)', ids['minecraft:grass_block'] !== undefined && held.includes(ids['minecraft:grass_block']), [held, ids['minecraft:grass_block']]],
    ['an endermite appears', all('minecraft:endermite').length === 1, null],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
