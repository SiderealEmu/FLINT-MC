// Spiders on a Bedrock client: run it while tools/spider_bot.py (Java) lets a spider climb
// out of a pit, a cave spider bite and a spider jockey shoot. Checks the actor types, the
// wallclimbing flag Geyser shows for the spider's climbing bit, the skeleton seated on the
// spider (SetActorLink type 1, riding flag), its arrows, and decoding.
// usage: node bspider.js <port>   (start it about 5 seconds before spider_bot.py; it stops
// 10 seconds after the jockey appears, or after 150 seconds)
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
const links = () => (got.set_entity_link || []).map(p => p.link)
const linked = (v, r, t) => links().some(l => BigInt(l.ridden_entity_id) === v && BigInt(l.rider_entity_id) === r && l.type === t)
const started = Date.now()
let jockeySeen = 0
const timer = setInterval(() => {
  if (!jockeySeen && all('minecraft:skeleton').length) jockeySeen = Date.now()
  if (!((jockeySeen && Date.now() - jockeySeen > 10000) || Date.now() - started > 150000)) return
  clearInterval(timer)
  const spiders = all('minecraft:spider'), caves = all('minecraft:cave_spider'), skeletons = all('minecraft:skeleton')
  const climber = spiders.find(s => flagValues(s, 'wallclimbing').includes(true))
  const jockey = spiders.find(s => skeletons.some(k => linked(s, k, 1)))
  const rider = skeletons.find(k => jockey !== undefined && linked(jockey, k, 1))
  const checks = [
    ['spiders, a cave spider and a skeleton appear (AddActor)', spiders.length === 2 && caves.length === 1 && skeletons.length === 1, [spiders.length, caves.length, skeletons.length]],
    ['a spider climbs (wallclimbing flag)', climber !== undefined, spiders.map(s => flagValues(s, 'wallclimbing'))],
    ['and lets go of the wall (flag cleared)', climber !== undefined && flagValues(climber, 'wallclimbing').lastIndexOf(false) > flagValues(climber, 'wallclimbing').indexOf(true), null],
    ['the skeleton rides a spider (link type 1)', rider !== undefined, links()],
    ['with the riding flag', rider !== undefined && flagValues(rider, 'riding').includes(true), null],
    ['and shoots (AddActor arrow)', all('minecraft:arrow').length >= 1, all('minecraft:arrow').length],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
