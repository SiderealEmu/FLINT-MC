// Bedrock command block check against a creative-mode Flint: an operator who taps a
// command block is sent its block actor and the editor (ContainerOpen, type command
// block), the editor's packet (CommandBlockUpdate) sets the command, the mode and the
// options, the block then runs, and a player who is no operator gets neither the editor
// nor a say in the block. Operators are told so in their abilities, also after /op.
// The server runs in creative mode with ops.json naming CmdOp:
//   [{"uuid":"00000000-0000-0000-0000-000000000000","name":"CmdOp","level":4,"bypassesPlayerLimit":false}]
// usage: node bcmdblock.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 500) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

function join(username) {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username, raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.on('packet', d => { (c.got[d.data.name] = c.got[d.data.name] || []).push(d.data.params) })
  c.on('error', e => { console.log('ERR', username, e && e.message); results.push([`no decode errors (${username})`, false, e && e.message]) })
  return new Promise(r => c.once('spawn', () => r(c)))
}
const count = (c, name) => (c.got[name] || []).length
const since = (c, name, n) => (c.got[name] || []).slice(n)
const at = (p, x, y, z) => p && p.x === x && p.y === y && p.z === z
const val = (a, k) => { const v = a && a.nbt && a.nbt.value && a.nbt.value[k]; return v && v.value }

async function main() {
  const op = await join('CmdOp')
  await sleep(1200)
  const guest = await join('CmdGuest')
  await sleep(1200)
  const sg = op.got.start_game[0].player_position
  const x = Math.floor(sg.x) + 2, y = Math.round(sg.y - 1.62), z = Math.floor(sg.z)
  const run = async (cmd, ms) => {
    op.got.text = []
    op.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(ms || 400)
    return (op.got.text || []).map(t => t.message)
  }
  const use = (c, bx, by, bz) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: bx, y: by, z: bz }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success' } } })
  const update = (c, mode, command, opts) => c.queue('command_block_update', Object.assign({ is_block: true, position: { x, y, z }, mode, needs_redstone: true, conditional: false,
    command, last_output: '', name: '', filtered_name: '', should_track_output: true, tick_delay: 0, execute_on_first_tick: true, last_output_is_raw_message: false }, opts || {}))
  const actor = (c, n) => since(c, 'block_entity_data', n).filter(p => at(p.position, x, y, z)).pop()
  const opened = (c, n) => since(c, 'container_open', n).filter(p => at(p.coordinates, x, y, z))

  await run('/gamemode creative @a')
  await run('/scoreboard objectives remove cbb'); await run('/scoreboard objectives add cbb dummy')
  await run(`/fill ${x - 1} ${y} ${z - 1} ${x + 1} ${y + 2} ${z + 1} air`)
  let r = await run(`/setblock ${x} ${y} ${z} command_block`, 600)
  check('the operator sets a command block', r.some(t => t.includes('Changed the block')), short(r))

  // ---- the editor opens for the operator only ----
  let be = count(op, 'block_entity_data'), co = count(op, 'container_open')
  use(op, x, y, z); await sleep(600)
  let a = actor(op, be), o = opened(op, co)
  check('tapping it sends the CommandBlock actor', val(a, 'id') === 'CommandBlock' && val(a, 'Command') === '' && val(a, 'LPCommandMode') === 0 && val(a, 'TrackOutput') === 1, short(a))
  check('and opens the editor (ContainerOpen, command block)', o.length === 1 && o[0].window_type === 'command_block', short(since(op, 'container_open', co)))
  be = count(guest, 'block_entity_data'); co = count(guest, 'container_open')
  use(guest, x, y, z); await sleep(600)
  check('a player who is no operator gets neither', !actor(guest, be) && !opened(guest, co).length, short([actor(guest, be), opened(guest, co)]))

  // ---- the editor's packet ----
  guest.got.text = []
  update(guest, 'repeat', 'say hacked', { needs_redstone: false }); await sleep(500)
  check('their editor packet is refused', (guest.got.text || []).some(t => /opped player in creative mode/.test(t.message)), short(guest.got.text))
  op.got.text = []
  let ub = count(op, 'update_block')
  update(op, 'repeat', 'scoreboard players add b cbb 1', { needs_redstone: false }); await sleep(1200)
  check('the operator is told the command is set', (op.got.text || []).some(t => t.message.includes('Command set: scoreboard players add b cbb 1')), short(op.got.text))
  check('the block changed (to a repeating command block)', since(op, 'update_block', ub).some(p => at(p.position, x, y, z)), short(since(op, 'update_block', ub).slice(0, 3)))
  r = await run('/scoreboard players get b cbb', 500)
  const n1 = +(((r.find(t => /b has \d+/.test(t)) || '').match(/b has (\d+)/) || [])[1] || 0)
  check('always active and repeating: it runs every tick', n1 >= 5, short(r))
  be = count(op, 'block_entity_data'); co = count(op, 'container_open')
  use(op, x, y, z); await sleep(600)
  a = actor(op, be)
  check('the editor now shows the command, the mode and the last output', val(a, 'Command') === 'scoreboard players add b cbb 1' && val(a, 'LPCommandMode') === 1 && val(a, 'LPRedstoneMode') === 0
    && val(a, 'auto') === 1 && val(a, 'SuccessCount') === 1 && /Added 1 to \[cbb\] for b/.test(val(a, 'LastOutput') || ''), short(a))

  // ---- chain, conditional, needs redstone ----
  ub = count(op, 'update_block')
  update(op, 'chain', 'say chained', { conditional: true, should_track_output: false }); await sleep(600)
  be = count(op, 'block_entity_data')
  use(op, x, y, z); await sleep(600)
  a = actor(op, be)
  check('chain, conditional, needs redstone, no output tracking', val(a, 'LPCommandMode') === 2 && val(a, 'LPCondionalMode') === 1 && val(a, 'LPRedstoneMode') === 1 && val(a, 'TrackOutput') === 0 && val(a, 'LastOutput') === '', short(a))
  r = await run(`/data get block ${x} ${y} ${z} Command`, 500)
  check('the Java data holds the same command', r.some(t => t.includes('say chained')), short(r))

  // The permission levels and the operator abilities travel in UpdateAbilities, and
  // follow /op and /deop.
  const perms = c => { const a = c.got.update_abilities || [], l = a[a.length - 1]; return l && [l.permission_level, l.command_permission] }
  const opAbility = c => { const a = c.got.update_abilities || [], l = a[a.length - 1]; return short(l && l.abilities) }
  check('the operator is told it is one', short(perms(op)) === short(['operator', 'operator']) && opAbility(op).includes('operator'), short(perms(op)) + ' ' + opAbility(op))
  check('the other player is a member', short(perms(guest)) === short(['member', 'normal']), short(perms(guest)))
  await run('/op CmdGuest', 600)
  check('/op makes a player an operator at once', short(perms(guest)) === short(['operator', 'operator']), short(perms(guest)))
  await run('/deop CmdGuest', 600)
  check('/deop takes it away again', short(perms(guest)) === short(['member', 'normal']), short(perms(guest)))

  await run(`/setblock ${x} ${y} ${z} air`); await run('/scoreboard objectives remove cbb')
  let fails = 0
  for (const [name, ok, detail] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + name + (ok ? '' : '  ' + detail)); if (!ok) fails++ }
  console.log(`${results.length - fails}/${results.length} passed`)
  op.disconnect(); guest.disconnect(); setTimeout(() => process.exit(fails ? 1 : 0), 300)
}
main()
