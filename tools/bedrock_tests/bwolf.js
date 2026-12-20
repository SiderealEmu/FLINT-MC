// Wolves on a Bedrock client: run it while tools/wolf_bot.py (Java) tames a wolf with
// bones, makes it sit and stand, walks off, has it attack a sheep and dyes its collar.
// Checks the taming actor events, the tamed and sitting flags, the blue collar, the
// wolf's swing (Animate), the sheep's hurt events, and the wolf sitting down once its
// owner logs off.
// usage: node bwolf.js <port>   (start it about 5 seconds before wolf_bot.py; it runs 60 seconds)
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
// Every metadata entry an actor got, oldest first: from AddActor, then SetActorData.
function metas(id) {
  const out = []
  for (const p of got.add_entity || []) if (rid(p) === id) out.push(...p.metadata)
  for (const p of got.set_entity_data || []) if (rid(p) === id) out.push(...p.metadata)
  return out
}
const flag = (id, name) => metas(id).some(m => m.key === 'flags' && m.value && m.value[name] === true)
const lastOf = (id, key) => { const m = metas(id).filter(m => m.key === key); return m.length ? m[m.length - 1].value : undefined }
setTimeout(() => {
  const all = type => (got.add_entity || []).filter(p => p.entity_type === type).map(rid)
  const wolves = all('minecraft:wolf'), sheep = all('minecraft:sheep')
  const w = wolves[0]
  const events = (got.entity_event || []).filter(p => w !== undefined && rid(p) === w).map(p => p.event_id)
  const tamedFlags = w !== undefined && flag(w, 'tamed')
  const sat = w !== undefined && flag(w, 'sitting')
  // Sitting after taming, then standing after the click. Once the Java owner logs off
  // the wolf sits again: vanilla SitWhenOrderedToGoal keeps a tamed animal sitting while
  // its owner is not in the level.
  const flagVals = w === undefined ? [] : metas(w).filter(m => m.key === 'flags').map(m => m.value)
  const sits = flagVals.map(f => f.sitting === true)
  const firstSit = sits.indexOf(true)
  const stood = firstSit >= 0 && sits.indexOf(false, firstSit) > firstSit
  const runs = []
  for (const v of sits) { if (runs.length && runs[runs.length - 1][0] === v) runs[runs.length - 1][1]++; else runs.push([v, 1]) }
  const collar = w === undefined ? undefined : lastOf(w, 'color')
  const swings = (got.animate || []).filter(p => w !== undefined && BigInt(p.runtime_entity_id) === w).length
  const sheepHurt = (got.entity_event || []).filter(p => sheep.includes(rid(p)) && p.event_id === 'hurt_animation').length
  const checks = [
    ['wolves appear (AddActor)', wolves.length >= 2, wolves.map(big)],
    ['taming events (smoke, then hearts)', events.includes('tame_success'), events],
    ['tamed flag', tamedFlags, null],
    ['sitting flag, then standing', sat && stood, runs],
    ['sits again once its owner logs off', runs.length >= 3 && runs[runs.length - 1][0] === true, runs],
    ['blue collar (colour 11)', collar === 11, collar],
    ['the wolf swings (Animate)', swings >= 1, swings],
    ['the sheep gets hurt', sheepHurt >= 2, sheepHurt],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 60000)
