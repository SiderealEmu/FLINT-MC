// Trial spawners and vaults on a Bedrock client: run it while tools/trial_bot.py (Java) runs
// a trial, turns it ominous, changes the mob with a spawn egg and then opens a vault with a
// trial key. The watcher is teleported beside them (in creative, so it starts nothing) and
// checks what a Bedrock client is sent: the trial spawner block actor with the mob's
// Bedrock identifier, the detection, spawning and ominous particles (LevelEvent 3611, 3612,
// 3616), the shutter, spawn and eject sounds, the pigs and the rewards, the ominous item
// spawner and its sounds, the vault's block actor (shown item, connected players), its
// activate / eject / deactivate animations (9811, 9813, 9812) and sounds, and that
// everything decodes.
// usage: node btrial.js <port>   (start it about 3 seconds before trial_bot.py)
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const BX = 40, BZ = -40, VZ = BZ + 10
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
  const at = z => p => p.position && p.position.x === BX && p.position.z === z
  const actors = z => all('block_entity_data').filter(at(z)).map(p => p.nbt && p.nbt.value ? p.nbt.value : {})
  // bedrock-protocol's names for some of these ids are older than the ids' meaning today,
  // so events are matched by number or by the name it gives that number.
  const EVENT = { 3611: 'particle_trial_spawner_detection', 3612: 'particle_trial_spawner_spawning', 3613: 'particle_trial_spawner_ejecting', 3615: 'particle_wolf_armor_break', 3616: 'ominous_item_spawner', 9811: 'animation_vault_activate', 9812: 'animation_vault_deactivate', 9813: 'animation_vault_eject_item' }
  const events = id => all('level_event').filter(p => p.event === id || p.event === EVENT[id])
  const around = (p, x, z, r) => Math.abs(p.position.x - (x + 0.5)) <= r && Math.abs(p.position.z - (z + 0.5)) <= r
  const sounds = () => all('level_sound_event').map(p => String(p.sound_id))
  // The Java bot's last step lets the vault fall asleep again: wait for that (at most five
  // minutes), then a little longer.
  const started = Date.now()
  while (Date.now() - started < 300000 && !(events(9813).length && events(9812).length)) await sleep(250)
  await sleep(3000)
  clearInterval(timer)

  const trial = actors(BZ), vault = actors(VZ)
  const type = a => a.spawn_data && a.spawn_data.value && a.spawn_data.value.TypeId && a.spawn_data.value.TypeId.value
  const pigs = all('add_entity').filter(p => p.entity_type === 'minecraft:pig' && around(p, BX, BZ, 4.6))
  // Stacks that merge where they land are sent again: count each item entity once.
  const items = z => [...new Set(all('add_item_entity').filter(p => around(p, BX, z, 0.3)).map(p => String(p.runtime_entity_id)))]
  const snd = sounds()
  const has = (...names) => names.every(n => snd.includes(n))
  const states = z => new Set(all('update_block').filter(at(z)).map(p => p.block_runtime_id))
  const connected = vault.map(a => a.connected_players && a.connected_players.value && a.connected_players.value.value ? a.connected_players.value.value.length : -1)
  const checks = [
    ['the watcher was brought to the spawner', Math.abs(eye.x - (BX + 3.5)) < 8 && Math.abs(eye.z - (BZ + 4.5)) < 8, eye],
    ['the trial spawner block actor shows a pig', trial.some(a => type(a) === 'minecraft:pig'), trial.slice(0, 2)],
    ['detection particles when the survival player is seen (LevelEvent 3611)', events(3611).filter(p => around(p, BX, BZ, 1.1)).length >= 1, [...new Set(all('level_event').map(p => p.event))]],
    ['four pigs over the two trials', pigs.length === 4, pigs.length],
    ['spawning particles at the spawner and at each mob (3612)', events(3612).length === 2 * pigs.length, events(3612).length],
    ['the spawn, shutter and eject sounds', has('trial_spawner.spawn_mob', 'trial_spawner.open_shutter', 'trial_spawner.eject_item', 'trial_spawner.close_shutter'), [...new Set(snd)]],
    ['a reward out of the top after each trial', items(BZ).length === 2, items(BZ).length],
    ['the spawner goes through its states (block updates)', states(BZ).size >= 6, states(BZ).size],
    ['Bad Omen turns it ominous (3616 at the spawner and the player)', events(3616).length === 2 && events(3616).some(p => around(p, BX, BZ, 1.1)), events(3616)],
    ['an ominous item spawner appears', all('add_entity').some(p => p.entity_type === 'minecraft:ominous_item_spawner'), [...new Set(all('add_entity').map(p => p.entity_type))]],
    ['with its sounds, and drops its item (3613)', has('ominous_item_spawner.spawn_item_begin', 'ominous_item_spawner.about_to_spawn_item', 'ominous_item_spawner.spawn_item') && events(3613).length >= 1, [...new Set(snd)]],
    ['the egg turns it into a cow trial', trial.some(a => type(a) === 'minecraft:cow'), trial.map(type)],
    ['the vault block actor shows an item and its range', vault.some(a => a.display_item && a.connected_particle_range), vault.slice(0, 2)],
    ['and the players it is connected to, none at the end', connected.includes(1) && connected.includes(2) && connected[connected.length - 1] === 0, connected],
    ['the vault wakes, ejects, is active again and sleeps (9811, 9813, 9811, 9812)', events(9811).length === 2 && events(9813).length >= 1 && events(9812).length === 1, [events(9811).length, events(9813).length, events(9812).length]],
    ['its loot comes out of the top, one stack per eject', items(VZ).length >= 1 && items(VZ).length === events(9813).length, [items(VZ), events(9813).length]],
    ['the key, shutter and eject sounds', has('vault.insert_item', 'vault.open_shutter', 'vault.eject_item', 'vault.close_shutter'), [...new Set(snd)]],
    ['a wrong item and a second key are turned away with their sounds', has('vault.insert_item_fail', 'vault.reject_rewarded_player'), [...new Set(snd)]],
    ['no decode errors', errors.length === 0, errors.slice(0, 3)],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + (pass ? '' : ' ' + short(v))); ok = ok && !!pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}
main()
