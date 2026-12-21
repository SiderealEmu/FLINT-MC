// Sculk on a Bedrock client: run it while tools/sculk_bot.py (Java) walks past a sculk
// sensor, stands on a shrieker and kills a mob beside a catalyst. The watcher is teleported
// next to the action and checks what a Bedrock client is sent: the sensor's block updates
// and its power.on / power.off sounds, the vibration signal (LevelEventGeneric 2027 with
// origin, target and time to live), the shriek (LevelEventGeneric 2035 and its sound), the
// warden's warning, darkness, the warden itself, the catalyst's bloom sound and the sculk
// charge events (2037 / 2038), and that everything decodes. At the end it walks past a
// sensor itself: a Bedrock player's steps are heard too.
// usage: node bsculk.js <port> [quick]   (start it about 3 seconds before sculk_bot.py;
// pass "quick" when the Java bot runs with "quick")
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const quick = process.argv[3] === 'quick'
const BX = 40, BZ = 40
const short = v => String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300)
const sleep = ms => new Promise(r => setTimeout(r, ms))

async function main() {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Watcher', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  const got = {}, errors = []
  let eye = null, rid = null, tick = 0n, texts = []
  c.on('packet', des => {
    const n = des.data.name, p = des.data.params
    ;(got[n] = got[n] || []).push(p)
    if (n === 'move_player' && rid !== null && BigInt(p.runtime_id) === rid) eye = { ...p.position }
    if (n === 'text') texts.push(short(p))
  })
  c.on('error', e => errors.push(String(e && e.message)))
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  rid = BigInt(start.runtime_entity_id)
  c.queue('set_local_player_as_initialized', { runtime_entity_id: start.runtime_entity_id })
  eye = { ...start.player_position }
  const input = () => c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: eye, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  })
  const timer = setInterval(() => { if (eye) input() }, 50)
  const all = n => got[n] || []
  // bedrock-protocol reads the generic event's id as a plain VarInt: 2027 shows as 4054.
  const generic = id => all('level_event_generic').filter(p => p.event_id === id || p.event_id === id * 2)
  const sounds = () => all('level_sound_event').map(p => String(p.sound_id))
  const updatesAt = (x, z) => all('update_block').filter(p => p.position.x === x && p.position.z === z)

  // The Java bot finishes by putting a sensor at (BX, y, BZ + 12) for this client: wait for
  // it (at most two minutes), then walk past it.
  const started = Date.now()
  const mine = () => updatesAt(BX, BZ + 12)
  while (Date.now() - started < 120000 && mine().length === 0) await sleep(250)
  const y = mine().length ? mine()[0].position.y : Math.round(eye.y - 1.62)
  await sleep(1500)
  const before = { ups: mine().length, vib: generic(2027).length, on: sounds().filter(s => s === 'power.on.sculk_sensor').length }
  if (mine().length) {
    const from = { ...eye }, to = { x: BX + 2.5, y: eye.y, z: BZ + 12.5 }
    const n = Math.ceil(Math.hypot(to.x - from.x, to.z - from.z) / 0.2)
    for (let i = 1; i <= n; i++) {
      eye = { x: from.x + (to.x - from.x) * i / n, y: from.y, z: from.z + (to.z - from.z) * i / n }
      await sleep(50)
    }
    await sleep(2500)
  }
  clearInterval(timer)

  const S = updatesAt(BX, BZ), ids = new Set(S.map(p => p.block_runtime_id))
  const vib = generic(2027), shriek = generic(2035), charge = generic(2037), pop = generic(2038)
  const snd = sounds()
  const nbt = p => JSON.stringify(p && p.nbt, (k, x) => typeof x === 'bigint' ? x.toString() : x) || ''
  const checks = [
    ['the watcher was brought to the sculk', Math.abs(eye.x - (BX + 2.5)) < 12 && Math.abs(eye.z - (BZ + 12.5)) < 12, eye],
    ['the sensor changes state (active, cooldown, inactive)', S.length >= 4 && ids.size >= 3, [S.length, ids.size]],
    ['a vibration signal flies to it (LevelEventGeneric 2027)', vib.length >= 1, all('level_event_generic').map(p => p.event_id).slice(0, 8)],
    ['with origin, target and time to live', /origin/.test(nbt(vib[0])) && /target/.test(nbt(vib[0])) && /timeToLive/.test(nbt(vib[0])) && /vec3/.test(nbt(vib[0])), nbt(vib[0]).slice(0, 260)],
    ['the sensor clicks on and off', snd.includes('power.on.sculk_sensor') && snd.includes('power.off.sculk_sensor'), [...new Set(snd)].slice(0, 12)],
    ['the shriek (LevelEventGeneric 2035 with its origin)', shriek.length >= 1 && /originX/.test(nbt(shriek[0])), nbt(shriek[0]).slice(0, 200)],
    ['the shrieker shrieks out loud', snd.includes('block.sculk_shrieker.shriek'), null],
    ['a warden answers', all('level_sound_event').some(p => String(p.sound_id) === 'nearby_close' && /warden/.test(String(p.entity_type))), null],
    ['darkness falls on the watcher too', all('mob_effect').some(p => BigInt(p.runtime_entity_id) === rid && Number(p.effect_id) === 30), all('mob_effect').map(p => p.effect_id).slice(0, 6)],
    ['the catalyst blooms with its sound', snd.includes('block.sculk_catalyst.bloom'), null],
    ['sculk charges show (LevelEventGeneric 2037 or 2038)', charge.length + pop.length >= 1 && /"x"/.test(nbt(charge[0] || pop[0])), nbt(charge[0] || pop[0]).slice(0, 200)],
    ['sculk spreads with its sound', snd.includes('block.sculk.spread'), null],
    ['a Bedrock player walking is heard by a sensor', mine().length - before.ups >= 2 && generic(2027).length > before.vib && snd.filter(s => s === 'power.on.sculk_sensor').length > before.on, [mine().length - before.ups, generic(2027).length - before.vib]],
    ['no decode errors', errors.length === 0, errors.slice(0, 3)],
  ]
  if (!quick) checks.splice(9, 0, ['the fourth warning brings a warden', all('add_entity').some(p => p.entity_type === 'minecraft:warden'), all('add_entity').map(p => p.entity_type).slice(0, 6)])
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + (pass ? '' : ' ' + short(v))); ok = ok && !!pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}
main()
