// Bedrock check of TNT and explosions against a survival-mode Flint: a redstone block lights
// TNT into a minecraft:tnt actor (0.49 above the block like Geyser draws it, ignited, fuse
// 80), it explodes 80 ticks later with the block explosion level event (origin in its NBT),
// the huge explosion particle and the explode sound, the crater arrives as block updates,
// the actor goes, and the player nearby is hurt and pushed away (set_entity_motion).
// The server must read console commands from a file: node btnt.js <port> <console file>
// appends "op BedTnt" to it.
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

let tick = 0n
function input(c, eye) {
  c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: eye, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  })
}

async function main() {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedTnt', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
  })
  c.on('error', e => console.log('ERR', e && e.message))
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  const spawn = start.player_position
  const me = start.runtime_entity_id
  let eye = { x: spawn.x, y: spawn.y, z: spawn.z }
  const timer = setInterval(() => input(c, eye), 50)
  fs.appendFileSync(consoleFile, 'op BedTnt\n')
  await sleep(3500)   // the op, and spawn protection
  const run = async (cmd, ms) => {
    c.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(ms || 300)
  }
  const feetY = Math.round(spawn.y - 1.62)
  const X = Math.floor(spawn.x) + 8, Z = Math.floor(spawn.z), y = feetY
  const at = (dx, dy, dz) => `${X + dx} ${y + dy} ${Z + dz}`
  const mark = () => Object.fromEntries(Object.entries(c.got).map(([k, v]) => [k, v.length]))
  const since = (m, n) => (c.got[n] || []).slice(m[n] || 0)
  const healths = m => since(m, 'update_attributes').flatMap(p => p.attributes.filter(a => a.name === 'minecraft:health').map(a => a.current))

  await run('gamerule natural_health_regeneration false')
  await run('difficulty normal')
  await run(`fill ${at(-6, 0, -4)} ${at(6, 6, 4)} air`)
  eye = { x: X - 4.5, y: y + 1.62, z: Z + 0.5 }
  await sleep(400)

  // ---- a redstone block lights TNT ----
  await run(`setblock ${at(0, 0, 0)} tnt`)
  let m = mark()
  await run(`setblock ${at(1, 0, 0)} redstone_block`, 400)
  const tnt = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:tnt')
  check('a redstone block lights TNT into a tnt actor', tnt.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  const t = tnt[0]
  check('drawn 0.49 above the block', t && Math.abs(t.position.y - (y + 0.49)) < 0.01 && Math.abs(t.position.x - (X + 0.5)) < 0.01, short(t && t.position))
  const meta = k => t && t.metadata.find(x => x.key === k)
  const flags = meta('flags')
  check('ignited, with an 80 tick fuse', flags && flags.value && flags.value.ignited && meta('fuse_length') && Number(meta('fuse_length').value) === 80, short(t && t.metadata))
  const hp0 = healths(m)
  await sleep(4300)
  const gen = since(m, 'level_event_generic')
  // The event id is a zigzag VarInt (gophertunnel Varint32, Cloudburst VarInts.writeInt,
  // PocketMine getVarInt); bedrock-protocol reads it as a plain VarInt, so 2026 shows as 4052.
  const ev = gen.find(p => p.event_id === 2026 || p.event_id === 4052 || p.event_id === 'particle_block_explosion')
  check('the block explosion level event', ev, short(gen))
  const origin = ev && JSON.stringify(ev.nbt)
  check('with the origin in its NBT', origin && /originX/.test(origin) && /originY/.test(origin) && /originZ/.test(origin), short(ev))
  const parts = since(m, 'spawn_particle_effect').map(p => p.particle_name)
  check('the huge explosion particle', parts.includes('minecraft:huge_explosion_emitter'), short(parts))
  const sounds = since(m, 'level_sound_event').map(p => String(p.sound_id))
  check('the explode sound', sounds.some(s => /^explode$/i.test(s)), short(sounds))
  const air = since(m, 'update_block').filter(p => p.position.y <= y)
  check('the crater comes as block updates', air.length >= 10, short(air.length))
  const gone = since(m, 'remove_entity').map(p => String(p.entity_id_self))
  check('the tnt actor goes', t && gone.includes(String(t.unique_id)), short(gone))
  const hp = healths(m)
  check('the player 5 blocks away is hurt', hp.length && Math.min(...hp) < 20 && Math.min(...hp) > 0, short([hp0, hp]))
  const push = since(m, 'set_entity_motion').filter(p => String(p.runtime_entity_id) === String(me))
  check('and pushed away from the blast', push.length && push[0].velocity.x < 0, short(push))
  await run('gamerule natural_health_regeneration true')
  await run('difficulty easy')

  clearInterval(timer)
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.close()
  process.exit(pass === results.length ? 0 : 1)
}
main().catch(e => { console.log('ERROR', e); process.exit(1) })
