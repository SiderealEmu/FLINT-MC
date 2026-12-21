// Silverfish, witches and phantoms on a Bedrock client: run it while tools/witch_bot.py (Java)
// lets silverfish out of infested blocks, has a witch throw and drink potions and a phantom
// swoop at the Java player. Checks the actor types, the witch's sounds and the potion in its
// hand, the phantom's scale (15% a size, as Geyser shows it) and sounds, and decoding.
// usage: node bwitch.js <port>   (start it about 5 seconds before witch_bot.py; it stops 3
// seconds after the phantom's bite, or after 170 seconds)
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
const scaleOf = p => { const m = (p.metadata || []).find(m => m.key === 'scale'); return m ? Math.round(m.value * 100) / 100 : null }
const all = type => (got.add_entity || []).filter(p => p.entity_type === type)
const soundsOf = type => (got.level_sound_event || []).filter(p => p.entity_type === type).map(p => String(p.sound_id))
const started = Date.now()
let bitten = 0
const timer = setInterval(() => {
  if (!bitten && soundsOf('minecraft:phantom').includes('attack')) bitten = Date.now()
  if (!((bitten && Date.now() - bitten > 3000) || Date.now() - started > 170000)) return
  clearInterval(timer)
  const witches = all('minecraft:witch').map(rid)
  const held = (got.mob_equipment || []).filter(p => witches.includes(rid(p)) && p.item && p.item.network_id !== 0)
  const witch = soundsOf('minecraft:witch'), phantom = soundsOf('minecraft:phantom')
  const checks = [
    ['silverfish appear (AddActor)', all('minecraft:silverfish').length >= 2, all('minecraft:silverfish').length],
    ['a witch throws a splash potion', witches.length >= 1 && all('minecraft:splash_potion').length >= 1 && witch.includes('throw'), [witches.length, all('minecraft:splash_potion').length]],
    ['it drinks (sound, a potion in its hand)', witch.includes('drink') && held.length >= 1, [...new Set(witch)]],
    ['a size 2 phantom is scaled 1.3', all('minecraft:phantom').some(p => scaleOf(p) === 1.3), all('minecraft:phantom').map(scaleOf)],
    ['it swoops and bites (swoop, attack)', phantom.includes('swoop') && phantom.includes('attack'), [...new Set(phantom)]],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
