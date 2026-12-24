// The Bedrock side of tools/history_bot.py: digs a block and places one, is told about its own
// doings, and sees both taken back.
// usage: node bhistory.js <port> [seconds]   (offline mode, creative, flat, operators may be made)
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const secs = +(process.argv[3] || 40)
let bad = 0
function check(name, ok, detail) { if (!ok) bad++; console.log((ok ? 'PASS ' : 'FAIL ') + name + (ok || detail === undefined ? '' : '  ' + short(detail))) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 600) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

async function main() {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'bed_h', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  const wrong = [], said = [], blocks = []
  let pos, rid, tick = 0n, next = {}
  c.on('error', e => wrong.push('error ' + (e && e.message)))
  c.on('kick', e => wrong.push('kick ' + short(e)))
  c.on('close', () => wrong.push('closed'))
  c.on('start_game', p => { pos = { ...p.player_position }; rid = BigInt(p.runtime_entity_id) })
  c.on('move_player', p => { if (BigInt(p.runtime_id) === rid && p.mode !== 'rotation') pos = { ...p.position } })
  c.on('text', p => said.push(p.message))
  c.on('command_output', p => said.push(...p.output.map(o => o.message_id)))
  c.on('update_block', p => blocks.push([p.position.x, p.position.y, p.position.z, p.block_runtime_id >>> 0]))
  await new Promise(r => c.once('spawn', r))
  c.queue('set_local_player_as_initialized', { runtime_entity_id: rid })
  const timer = setInterval(() => {
    c.queue('player_auth_input', Object.assign({
      pitch: 0, yaw: 0, position: pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
      input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
      interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
      analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
    }, next))
    next = {}
  }, 50)
  const run = async (cmd, ms = 500) => {
    const n = said.length
    c.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(ms)
    return said.slice(n).join('\n')
  }
  const dig = async (x, y, z) => { next = { block_action: [{ action: 'start_break', position: { x, y, z }, face: 1 }], input_data: ['block_action', 'vertical_collision'] }; await sleep(300) }
  const at = (x, y, z) => blocks.filter(b => b[0] === x && b[1] === y && b[2] === z).map(b => b[3])

  // (The other script makes us an operator by and by: until then commands are refused.)
  for (let i = 0; i < 40 && !/Teleported|teleport/.test(await run('/tp @s 11.5 -60 3.5', 300)); i++);
  await sleep(500)
  await dig(12, -61, 2)
  await run('/setblock 13 -60 2 emerald_block')
  const told = await run('/history player bed_h')
  check('a Bedrock operator reads the history', /removed grass block at 12 -61 2/.test(told) && /placed emerald block \(command\)/.test(told), told)
  await run('/history inspect')
  let n = said.length
  await dig(13, -60, 2)
  await sleep(300)
  check('a click tells what happened to a block', /placed emerald block/.test(said.slice(n).join('\n')), said.slice(n))
  await run('/history inspect')
  const before = [at(12, -61, 2).length, at(13, -60, 2).length]
  await run('/tag @s add dug')
  const both = () => at(12, -61, 2).length > before[0] && at(13, -60, 2).length > before[1]
  for (let i = 0; i < 100 && !both(); i++) await sleep(250)
  await sleep(1000)
  check('and sees the rollback', both(), [at(12, -61, 2), at(13, -60, 2), before])
  check('stayed connected', !wrong.length, wrong)
  clearInterval(timer)
  console.log(bad ? 'FAILED' : 'ALL OK')
  process.exit(bad ? 1 : 0)
}
setTimeout(() => { console.log('FAIL out of time'); process.exit(1) }, secs * 1000)
main()
