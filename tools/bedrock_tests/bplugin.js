// Bedrock plugin check: a Bedrock player on a server running the showcase plugin
// (plugin-sdk/examples/showcase) gets what the plugin does, with nothing installed on the
// client: welcome message and title, plugin commands in the command list (with their
// descriptions), replies, the chat filter, protected gold blocks, no TNT, timers, /plugins.
// The server runs in creative mode on a flat world, reading console commands from a file:
//   node bplugin.js <port> <console file>      (appends "op BedPlug" to it partway through)
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

let tick = 0n
function input(c, pos, extra) {
  c.queue('player_auth_input', Object.assign({
    pitch: 90, yaw: 0, position: { x: pos.x, y: pos.y, z: pos.z }, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 90, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: -1, z: 0 }, raw_move_vector: { x: 0, z: 0 },
  }, extra || {}))
}

async function main() {
  fs.appendFileSync(consoleFile, 'deop BedPlug\n') // a clean start after an earlier run
  await sleep(300)
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedPlug', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
  })
  c.on('error', e => console.log('ERR', e && e.message))
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  await sleep(1200)
  const texts = () => (c.got.text || []).map(t => t.message)
  const run = async (cmd, ms) => {
    c.got.text = []
    c.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(ms || 400)
    return texts()
  }
  const chat = async (msg) => {
    c.got.text = []
    c.queue('text', { needs_translation: false, category: 'authored', type: 'chat', source_name: 'BedPlug', message: msg, xuid: '', platform_chat_id: '', has_filtered_message: false })
    await sleep(400)
    return texts()
  }

  const welcome = texts().find(t => t.includes('Welcome, BedPlug!'))
  check('the plugin welcomes a Bedrock player', welcome && welcome.includes('Bedrock Edition'), short(texts()))
  const title = (c.got.set_title || []).find(t => t.type === 'set_title')
  check('the welcome title shows', title && title.text.includes('Hi BedPlug'), short(c.got.set_title))
  const cmds = () => { const l = c.got.available_commands || []; return l.length ? l[l.length - 1].command_data : [] }
  const names = cmds().map(d => d.name)
  check('plugin commands are in the command list', ['hello', 'spawn', 'kit', 'later', 'where', 'whereami', 'plugins'].every(n => names.includes(n)) && !names.includes('setblock-here'), names.join(' '))
  const hello = cmds().find(d => d.name === 'hello')
  check('plugin commands carry their description', hello && hello.description === 'Say hello to someone', short(hello))

  let r = await run('/hello')
  check('/hello replies', r.some(t => t.includes('Hello, BedPlug!')), short(r))
  r = await run('/hello Alex')
  check('/hello takes an argument', r.some(t => t.includes('Hello, Alex!')), short(r))
  r = await run('/where')
  check('/where reads the player', r.some(t => t.startsWith('You are at ') && t.includes('Creative')), short(r))

  r = await chat('!psst')
  check('the plugin keeps a message private', r.some(t => t.includes('(only you can see this) psst')) && !r.some(t => t.includes('<BedPlug> !psst')), short(r))
  r = await chat('what the darn')
  check('the plugin rewrites chat', r.some(t => t.includes('<BedPlug> what the d*rn')), short(r))

  c.got.inventory_slot = []
  r = await run('/kit', 800)
  check('/kit gives items', r.some(t => t.includes('You now have 3 diamonds')) && (c.got.inventory_slot || []).length >= 1, short(r) + ' slots ' + (c.got.inventory_slot || []).length)
  r = await run('/later', 1200)
  check('a plugin timer fires', r.some(t => t.includes('Later!')), short(r))

  fs.appendFileSync(consoleFile, 'op BedPlug\n')
  await sleep(900)
  check('/op adds the operator command', cmds().some(d => d.name === 'setblock-here'), cmds().map(d => d.name).filter(n => !['hello'].includes(n)).length + ' commands')
  r = await run('/setblock-here minecraft:glass')
  check('the plugin sets and reads blocks', r.some(t => t.includes('Now minecraft:glass')), short(r))

  // Protected gold block: a creative break is cancelled and the block stays.
  const eye = start.player_position
  const bx = Math.floor(eye.x) + 1, by = Math.floor(eye.y - 1.62) - 1, bz = Math.floor(eye.z)
  await run(`/setblock ${bx} ${by} ${bz} minecraft:gold_block`)
  for (let i = 0; i < 4; i++) { input(c, eye); await sleep(50) }
  c.got.text = []; c.got.update_block = []
  input(c, eye, { block_action: [{ action: 'start_break', position: { x: bx, y: by, z: bz }, face: 1 }] })
  for (let i = 0; i < 6; i++) { input(c, eye); await sleep(50) }
  await sleep(300)
  const tip = (c.got.text || []).find(t => t.type === 'tip' && t.message.includes('Gold blocks are protected'))
  const back = (c.got.update_block || []).some(p => p.position.x === bx && p.position.y === by && p.position.z === bz)
  check('breaking a gold block is cancelled', tip && back, short(c.got.text) + ' ' + short(c.got.update_block))
  r = await run(`/execute if block ${bx} ${by} ${bz} minecraft:gold_block`)
  check('the gold block is still there', r.some(t => t.includes('Test passed')), short(r))

  // No TNT: clicking the top of the ground block next to it.
  await run('/clear')
  c.got.inventory_slot = []
  await run('/give BedPlug minecraft:tnt', 600)
  const slotPk = (c.got.inventory_slot || []).filter(p => p.item && p.item.network_id !== 0).pop()
  const held = slotPk ? slotPk.item : { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }
  c.got.text = []
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: bx, y: by + 1, z: bz + 1 }, face: 1, hotbar_slot: slotPk ? slotPk.slot : 0, hand: 'main_hand',
      held_item: held, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(500)
  const noTnt = texts().some(t => t.includes('No TNT here!'))
  r = await run(`/execute if block ${bx} ${by + 2} ${bz + 1} minecraft:air`)
  check('placing TNT is cancelled', noTnt && r.some(t => t.includes('Test passed')), short(texts()) + ' ' + short(r))

  r = await run('/plugins')
  check('/plugins lists the plugin', r.some(t => t.includes('showcase 0.1.0')), short(r))
  await run(`/tp BedPlug ${bx + 15} ${by + 3} ${bz + 15}`, 500)
  c.got.move_player = []
  r = await run('/spawn', 600)
  const mv = (c.got.move_player || []).pop()
  check('/spawn teleports', r.some(t => t.includes('Whoosh!')) && mv && Math.abs(mv.position.x - (bx + 15)) > 5, short(r) + ' ' + short(mv && mv.position))

  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' -- ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.close()
  process.exit(0)
}
main()
setTimeout(() => { console.log('TIMEOUT'); process.exit(1) }, 40000)
