// Piglins on a Bedrock client: run it while tools/piglin_bot.py (Java) summons armed and
// baby piglins, lets one barter gold ingots, has one attack the Java player and another
// shoot a crossbow, angers one by opening a chest, and lets one turn into a zombified
// piglin. Checks the actor type, the weapons in their hands, the gold in an off hand with
// the admiring flag, the variant that picks Bedrock's attack animation (as Geyser shows it:
// 0 with a crossbow, 1 otherwise), the crossbow pose (charging, then loaded: charged and
// using the item, with the charge amount), the baby flag, the mob targeting itself while it
// fights, the shaking of a piglin about to turn, the sounds, the bartered items, the
// arrows, the zombified piglin, and decoding.
// usage: node bpiglin.js <port>   (start it about 5 seconds before piglin_bot.py; it stops
// 4 seconds after the armour stand that ends the Java test appears, or after 175 s)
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
const flagValues = (id, name) => metas(id).filter(m => (m.key === 'flags' || m.key === 'flags_extended') && m.value && name in m.value).map(m => m.value[name] === true)
const meta = (id, key) => metas(id).filter(m => m.key === key).map(m => m.value)
const all = type => [...new Set((got.add_entity || []).filter(p => p.entity_type === type).map(rid))]
const soundsOf = type => [...new Set((got.level_sound_event || []).filter(p => p.entity_type === type).map(p => String(p.sound_id)))]
const swingsOf = id => (got.animate || []).filter(p => rid(p) === id && p.action_id === 'swing_arm').length
const equipped = (id, offhand) => (got.mob_equipment || []).filter(p => rid(p) === id && (p.window_id === 'offhand') === offhand && p.item && p.item.network_id).map(p => p.item.network_id)
const heldBy = id => equipped(id, false)
const started = Date.now()
let end = 0
const timer = setInterval(() => {
  if (!end && all('minecraft:armor_stand').length >= 1) end = Date.now()
  if (!((end && Date.now() - end > 4000) || Date.now() - started > 175000)) return
  clearInterval(timer)
  const piglins = all('minecraft:piglin'), zombified = all('minecraft:zombie_pigman')
  const ps = soundsOf('minecraft:piglin')
  const targets = id => meta(id, 'target_eid').map(v => BigInt(v))
  const fought = piglins.filter(p => targets(p).some(v => v === p))
  const armed = piglins.filter(p => heldBy(p).length > 0)
  const offhand = piglins.filter(p => equipped(p, true).length > 0)
  // Flags 64 and up come in flags_extended as bit (flag - 64), and minecraft-data's names
  // for them are one too early (its first list has 65 names): ADMIRING (94) reads as
  // celebrating_special. A piglin done admiring must be told so (the word is sent as 0).
  const ext = (id, name) => metas(id).filter(m => m.key === 'flags_extended' && m.value).map(m => m.value[name] === true)
  const admiring = piglins.filter(p => ext(p, 'celebrating_special').includes(true))
  const doneAdmiring = admiring.filter(p => ext(p, 'celebrating_special').slice(-1)[0] === false)
  const variants = [...new Set(piglins.flatMap(p => meta(p, 'variant')))]
  const charging = piglins.filter(p => flagValues(p, 'charge_attack').includes(true))
  const charged = piglins.filter(p => flagValues(p, 'charged').includes(true) && flagValues(p, 'action').includes(true))
  const amounts = [...new Set(piglins.flatMap(p => meta(p, 'charge_amount')))]
  const babies = piglins.filter(p => flagValues(p, 'baby').includes(true))
  const shook = piglins.filter(p => flagValues(p, 'vibrating').includes(true))
  const steady = piglins.filter(p => !flagValues(p, 'vibrating').includes(true))
  const items = (got.add_item_entity || []).length
  const arrows = all('minecraft:arrow')
  const checks = [
    ['piglins appear (AddActor)', piglins.length >= 12, piglins.length],
    ['grown ones hold their weapons', armed.length >= 6, [armed.length, [...new Set(piglins.flatMap(heldBy))]]],
    ['a piglin holds gold in its off hand', offhand.length >= 1, offhand.length],
    ['and is admiring it (flag), then stops', admiring.length >= 1 && doneAdmiring.length >= 1, [admiring.length, doneAdmiring.length]],
    ['variant 0 with a crossbow, 1 otherwise (Bedrock\'s attack animation)', variants.includes(0) && variants.includes(1), variants],
    ['a piglin pulls its crossbow\'s string (charging)', charging.length >= 1, charging.length],
    ['and holds it loaded (charged and using it)', charged.length >= 1, charged.length],
    ['with the charge amount', amounts.includes(64) && amounts.includes(127), amounts],
    ['baby piglins carry the baby flag', babies.length >= 1, babies.length],
    ['a piglin that fights targets itself (or Bedrock shows no attack)', fought.length >= 2, fought.length],
    ['piglins swing their arm at their prey', piglins.filter(p => swingsOf(p) > 0).length >= 2, piglins.map(swingsOf).filter(n => n > 0)],
    ['piglins about to turn shake; immune ones do not', shook.length >= 1 && steady.length >= 4, [shook.length, steady.length]],
    ['the admiring and angry sounds', ps.includes('admire') && ps.includes('angry'), ps],
    ['the sound of turning', ps.includes('converted_to_zombified'), ps],
    ['bartered items fly out', items >= 2, items],
    ['arrows from the crossbow', arrows.length >= 1, arrows.length],
    ['the zombified piglin appears, holding the sword', zombified.length === 1 && heldBy(zombified[0]).length > 0, [zombified.length, zombified.flatMap(heldBy)]],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => big(x))); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 1000)
