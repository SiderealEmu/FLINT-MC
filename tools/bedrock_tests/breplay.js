// The Bedrock half of tools/replay_bot.py, which starts it: joins, stands where the server puts it,
// runs the commands that come on its input ("cmd /replay"), presses buttons of forms ("press 0")
// and writes what the client is shown, a JSON object a line.
// usage: node breplay.js <port> <name>
const bedrock = require('bedrock-protocol')
const [port, name] = [+process.argv[2], process.argv[3]]
const say = o => console.log(JSON.stringify(o, (k, v) => typeof v === 'bigint' ? v.toString() : v))

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const leave = () => { try { c.disconnect() } catch (e) {} setTimeout(() => process.exit(0), 200) }
let me, eye, tick = 0n, form
const at = p => [p.x, p.y, p.z].map(v => Math.round(v * 100) / 100)
c.on('error', e => say({ error: String(e && e.message) }))
c.on('close', () => { say({ closed: true }); process.exit(0) })
c.on('packet', des => {
  const { name: n, params: p } = des.data
  if (n === 'start_game') { me = String(p.runtime_entity_id); eye = { ...p.player_position }; say({ start: me, mode: p.player_gamemode }) }
  if (n === 'change_dimension') {
    eye = { ...p.position }
    say({ dimension: p.dimension, at: at(p.position) })
    if (p.loading_screen_id !== undefined) setTimeout(() => c.queue('serverbound_loading_screen', { type: 2, loading_screen_id: p.loading_screen_id }), 200)
  }
  if (n === 'move_player') { if (String(p.runtime_id) === me) { eye = { ...p.position }; say({ placed: at(p.position) }) } else say({ moved: String(p.runtime_id), at: at(p.position) }) }
  if (n === 'move_entity' || n === 'move_entity_delta') say({ moved: String(p.runtime_entity_id) })
  if (n === 'set_player_game_type') say({ mode: p.gamemode })
  if (n === 'text') say({ text: p.message })
  if (n === 'disconnect') { say({ kicked: p.message }); setTimeout(leave, 100) }
  if (n === 'player_list') for (const r of [].concat((p.records && p.records.records) || p.records || [])) if (r.username) say({ listed: r.username, id: String(r.entity_unique_id) })
  if (n === 'add_player') say({ player: p.username, id: String(p.runtime_id), at: at(p.position) })
  if (n === 'add_entity') say({ entity: p.entity_type, id: String(p.runtime_id) })
  if (n === 'remove_entity') say({ removed: String(p.entity_id_self) })
  if (n === 'update_block') say({ block: [p.position.x, p.position.y, p.position.z], state: p.block_runtime_id })
  if (n === 'camera_instruction') say({ camera: true })
  if (n === 'modal_form_request') { form = p.form_id; say({ form: JSON.parse(p.data) }) }
  if (n === 'available_commands') say({ commands: p.command_data.map(d => d.name).filter(x => /^(replay|watch)$/.test(x)) })
  if (n === 'level_chunk') say({ chunk: [p.x, p.z] })
})
c.once('spawn', () => {
  c.queue('set_local_player_as_initialized', { runtime_entity_id: BigInt(me) })
  setInterval(() => c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: eye, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  }), 50)
  say({ spawned: true })
})
let rest = ''
process.stdin.on('data', d => {
  const lines = (rest + d).split('\n')
  rest = lines.pop()
  for (const l of lines) {
    if (l === 'leave') return leave()
    if (l.startsWith('cmd ')) c.queue('command_request', { command: l.slice(4), origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    if (l.startsWith('press ')) c.queue('modal_form_response', { form_id: form, has_response_data: true, data: l.slice(6) + '\n', has_cancel_reason: false })
  }
})
process.stdin.on('end', leave)
