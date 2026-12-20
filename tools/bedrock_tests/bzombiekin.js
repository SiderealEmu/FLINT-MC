// Zombie relatives on a Bedrock client: run it while tools/zombie_kin_bot.py (Java) cures zombie
// villagers, has a zombie infect a villager, angers zombified piglins and lets a drowned throw
// its trident. Checks the actor types, villager professions, biome types and trade tiers in
// Bedrock's numbering (as Geyser maps them), the curing flags and sounds, the zombified piglin
// anger sound, the trident and decoding.
// usage: node bzombiekin.js <port>   (start it about 5 seconds before zombie_kin_bot.py; it
// stops 3 seconds after the trident appears, or after 160 seconds)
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
const lastOf = (id, key) => { const m = metas(id).filter(m => m.key === key); return m.length ? m[m.length - 1].value : undefined }
const trade = id => [lastOf(id, 'variant'), lastOf(id, 'mark_variant'), lastOf(id, 'trade_tier')]
const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)
const started = Date.now()
let tridentSeen = 0
const timer = setInterval(() => {
  if (!tridentSeen && all('minecraft:thrown_trident').length) tridentSeen = Date.now()
  if (!((tridentSeen && Date.now() - tridentSeen > 3000) || Date.now() - started > 160000)) return
  clearInterval(timer)
  const zvs = all('minecraft:zombie_villager_v2'), vs = all('minecraft:villager_v2')
  const sounds = (got.level_sound_event || []).map(p => p.sound_id)
  const checks = [
    ['zombie villagers and villagers appear (AddActor)', zvs.length >= 3 && vs.length >= 2, [zvs.length, vs.length]],
    ['the first zombie villager has a profession, a biome type and trade tier 0', zvs.length && trade(zvs[0])[0] >= 0 && trade(zvs[0])[0] <= 14 && trade(zvs[0])[1] >= 0 && trade(zvs[0])[1] <= 6 && trade(zvs[0])[2] === 0, zvs.map(trade)],
    ['a cured zombie villager is transforming and shaking', zvs.some(z => flag(z, 'transforming') && flag(z, 'vibrating')), null],
    ['curing sounds (remedy, unfect)', sounds.includes('remedy') && sounds.includes('unfect'), sounds.filter(s => ['remedy', 'unfect'].includes(s))],
    ['the cured villager is a snowy librarian (variant 5, mark 4, tier 1)', vs.some(v => same(trade(v), [5, 4, 1])), vs.map(trade)],
    ['the infected villager keeps desert farmer (variant 1, mark 1, tier 0)', zvs.some(z => same(trade(z), [1, 1, 0])), zvs.map(trade)],
    ['zombified piglins (zombie_pigman) appear and get mad', all('minecraft:zombie_pigman').length >= 2 && sounds.includes('mad'), all('minecraft:zombie_pigman').length],
    ['a drowned throws a trident', all('minecraft:drowned').length >= 1 && all('minecraft:thrown_trident').length >= 1 && sounds.includes('item.trident.throw'), null],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
