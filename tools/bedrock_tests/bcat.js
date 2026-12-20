// Cats on a Bedrock client: run it while tools/cat_bot.py (Java) tames a cat with cod,
// stands it up, dyes its collar, lets it sit on a chest and lie on a bed, and spawns a wild
// cat that hunts a rabbit. Checks the cat's variant, the taming actor events, the tamed,
// sitting and resting flags, the blue collar, the purr sound and the rabbit's hurt events.
// usage: node bcat.js <port>   (start it about 5 seconds before cat_bot.py; it stops once
// the rabbit has been hurt twice and the Java player has left, or after 150 seconds)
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
const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
const rabbitHurt = () => (got.entity_event || []).filter(p => all('minecraft:rabbit').includes(rid(p)) && p.event_id === 'hurt_animation').length
// The Java player leaving shows as a player list removal.
const javaLeft = () => (got.player_list || []).some(p => p.records && p.records.type === 'remove')
const started = Date.now()
const timer = setInterval(() => {
  if (!((rabbitHurt() >= 2 && javaLeft()) || Date.now() - started > 150000)) return
  clearInterval(timer)
  const cats = all('minecraft:cat')
  const t = cats[0]
  const variant = t === undefined ? undefined : lastOf(t, 'variant')
  const events = (got.entity_event || []).filter(p => t !== undefined && rid(p) === t).map(p => p.event_id)
  const sits = t === undefined ? [] : metas(t).filter(m => m.key === 'flags').map(m => m.value.sitting === true)
  const firstSit = sits.indexOf(true)
  const stood = firstSit >= 0 && sits.indexOf(false, firstSit) > firstSit
  const collar = t === undefined ? undefined : lastOf(t, 'color')
  const sounds = (got.level_sound_event || []).filter(p => p.entity_type === 'minecraft:cat').map(p => p.sound_id)
  const steps = (got.level_sound_event || []).filter(p => p.entity_type === 'minecraft:cat' && p.sound_id === 'step' && p.extra_data !== -1).map(p => p.extra_data)
  const checks = [
    ['two cats appear (AddActor)', cats.length >= 2, cats.map(big)],
    ['the cat has a variant (0..10)', typeof variant === 'number' && variant >= 0 && variant <= 10, variant],
    ['taming events (hearts)', events.includes('tame_success'), events],
    ['tamed flag', t !== undefined && flag(t, 'tamed'), null],
    ['sitting flag, then standing', stood, sits.length],
    ['blue collar (colour 11)', collar === 11, collar],
    ['resting flag (lying on the bed)', t !== undefined && flag(t, 'resting'), null],
    ['the cat purrs', sounds.includes('purr'), [...new Set(sounds)]],
    ['cats step on blocks (step with a block id)', steps.length >= 2, steps.slice(0, 3)],
    ['the wild cat hurts the rabbit', rabbitHurt() >= 1, rabbitHurt()],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
