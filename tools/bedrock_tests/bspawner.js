// Mob spawners on a Bedrock client: run it while tools/spawner_bot.py (Java) sets up a pig
// spawner, lets it fill up, changes its mob with a spawn egg and then with /data. The
// watcher is teleported next to it and checks what a Bedrock client is sent: the MobSpawner
// block actor with the mob's Bedrock identifier and display size (and again after each
// change), the flames (LevelEvent 2004), the pigs themselves, the block event, and that
// everything decodes.
// usage: node bspawner.js <port>   (start it about 3 seconds before spawner_bot.py)
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const BX = 40, BZ = -40
const short = v => String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300)
const sleep = ms => new Promise(r => setTimeout(r, ms))

async function main() {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Watcher', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  const got = {}, errors = []
  let eye = null, rid = null, tick = 0n
  c.on('packet', des => {
    const n = des.data.name, p = des.data.params
    ;(got[n] = got[n] || []).push(p)
    if (n === 'move_player' && rid !== null && BigInt(p.runtime_id) === rid) eye = { ...p.position }
  })
  c.on('error', e => errors.push(String(e && e.message)))
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  rid = BigInt(start.runtime_entity_id)
  c.queue('set_local_player_as_initialized', { runtime_entity_id: start.runtime_entity_id })
  eye = { ...start.player_position }
  const timer = setInterval(() => {
    if (eye) c.queue('player_auth_input', {
      pitch: 0, yaw: 0, position: eye, move_vector: { x: 0, z: 0 }, head_yaw: 0,
      input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
      interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
      transaction: undefined, item_stack_request: undefined, block_action: undefined,
      vehicle_rotation: undefined, predicted_vehicle: undefined,
      analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
    })
  }, 50)
  const all = n => got[n] || []
  const at = p => p.position && p.position.x === BX && p.position.z === BZ
  const actors = () => all('block_entity_data').filter(at).map(p => p.nbt && p.nbt.value ? p.nbt.value : {})
  const ident = a => a.EntityIdentifier && a.EntityIdentifier.value
  // The Java bot ends with a cow spawner: wait for it (at most three minutes), then a
  // little longer for the cows.
  const started = Date.now()
  while (Date.now() - started < 180000 && !actors().some(a => ident(a) === 'minecraft:cow')) await sleep(250)
  await sleep(6000)
  clearInterval(timer)

  const a = actors()
  const pig = a.find(x => ident(x) === 'minecraft:pig')
  const near = p => Math.abs(p.position.x - (BX + 0.5)) <= 4.6 && Math.abs(p.position.z - (BZ + 0.5)) <= 4.6
  const pigs = all('add_entity').filter(p => p.entity_type === 'minecraft:pig' && near(p))
  const cows = all('add_entity').filter(p => p.entity_type === 'minecraft:cow' && near(p))
  const flames = all('level_event').filter(p => (p.event === 'particle_spawn' || p.event === 2004) && Math.abs(p.position.x - (BX + 0.5)) < 1 && Math.abs(p.position.z - (BZ + 0.5)) < 1)
  const checks = [
    ['the watcher was brought to the spawner', Math.abs(eye.x - (BX + 3.5)) < 8 && Math.abs(eye.z - (BZ + 4.5)) < 8, eye],
    ['the spawner is a MobSpawner block actor showing a pig', !!pig && pig.id && pig.id.value === 'MobSpawner', a.slice(0, 2)],
    ['with its delays and the display size', !!pig && pig.MinSpawnDelay && pig.MinSpawnDelay.value === 60 && pig.DisplayEntityWidth && pig.DisplayEntityWidth.value > 0.5 && pig.DisplayEntityScale && pig.DisplayEntityScale.value === 1, pig],
    ['pigs appear around it, six at most', pigs.length >= 1 && pigs.length <= 6, pigs.length],
    ['with flames at the spawner for each mob (LevelEvent 2004)', flames.length >= 1 && flames.length === pigs.length + cows.length, [flames.length, pigs.length, cows.length, [...new Set(all('level_event').map(p => p.event))].slice(0, 8)]],
    ['the block event that restarts the countdown', all('block_event').some(p => at(p)), all('block_event').slice(0, 2)],
    ['the egg turns it into a zombie spawner', a.some(x => ident(x) === 'minecraft:zombie'), a.map(ident)],
    ['/data turns it into a cow spawner, and cows come', a.some(x => ident(x) === 'minecraft:cow') && cows.length >= 1, a.map(ident)],
    ['no decode errors', errors.length === 0, errors.slice(0, 3)],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + (pass ? '' : ' ' + short(v))); ok = ok && !!pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}
main()
