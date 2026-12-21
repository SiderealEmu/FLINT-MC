// Bedrock structure block check against a creative-mode Flint: every client gets a
// structure block's settings as a StructureBlock block actor, an operator who taps one is
// shown the structure block screen (ContainerOpen, type structure editor), the screen's
// packet (StructureBlockUpdate) sets the fields and its Save and Load buttons save and
// place the structure, the screen's question "is this structure saved?" is answered, and a
// player who is no operator gets no screen and no say. Jigsaw blocks open their editor and
// take its fields the same way.
// The server runs in creative mode with ops.json naming CmdOp:
//   [{"uuid":"00000000-0000-0000-0000-000000000000","name":"CmdOp","level":4,"bypassesPlayerLimit":false}]
// usage: node bstructblock.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 600) }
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
const at = (p, q) => p && p.x === q.x && p.y === q.y && p.z === q.z
const val = (a, k) => { const v = a && a.nbt && a.nbt.value && a.nbt.value[k]; return v && v.value }

async function main() {
  const op = await join('CmdOp')
  await sleep(1200)
  const guest = await join('CmdGuest')
  await sleep(1200)
  const sg = op.got.start_game[0].player_position
  const x = Math.floor(sg.x) + 2, y = Math.round(sg.y - 1.62), z = Math.floor(sg.z)
  const S = { x, y, z }, L = { x, y, z: z + 6 }, J = { x: x + 4, y, z }
  const run = async (cmd, ms) => {
    op.got.text = []
    op.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(ms || 400)
    return (op.got.text || []).map(t => t.message)
  }
  const use = (c, p) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: p, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success' } } })
  const settings = o => Object.assign({ palette_name: 'default', ignore_entities: true, ignore_blocks: false, non_ticking_players_and_ticking_areas: false, size: { x: 0, y: 0, z: 0 },
    structure_offset: { x: 0, y: 1, z: 0 }, last_editing_player_unique_id: 0n, rotation: 'none', mirror: 'none', animation_mode: 'none', animation_duration: 0, integrity: 100, seed: 0,
    pivot: { x: 0, y: 0, z: 0 } }, o || {})
  // Structure block types: 0 data, 1 save, 2 load, 3 corner.
  const update = (c, p, type, name, set, trigger) => c.queue('structure_block_update', { position: p, structure_name: name, filtered_structure_name: '', data_field: 'note', include_players: false,
    show_bounding_box: true, structure_block_type: type, settings: settings(set), redstone_save_mode: 0, should_trigger: !!trigger, water_logged: false, keep_structure_void: false })
  const ask = (c, name, kind) => c.queue('structure_template_data_export_request', { name, position: S, settings: settings(), request_type: kind })
  const actor = (c, p, n) => since(c, 'block_entity_data', n).filter(q => at(q.position, p)).pop()
  const opened = (c, p, n) => since(c, 'container_open', n).filter(q => at(q.coordinates, p))
  const said = (c, re) => (c.got.text || []).some(t => re.test(t.message))

  await run('/gamemode creative @a')
  await run(`/fill ${x - 1} ${y} ${z - 2} ${x + 5} ${y + 3} ${z + 9} air`)
  let be = count(op, 'block_entity_data')
  let r = await run(`/setblock ${x} ${y} ${z} structure_block[mode=save]{mode:"SAVE",name:"bot:first",posY:1,sizeX:3,sizeY:2,sizeZ:1,integrity:0.5f,mirror:"FRONT_BACK",rotation:"CLOCKWISE_90"}`, 600)
  check('the operator sets a structure block', r.some(t => t.includes('Changed the block')), short(r))
  let a = actor(op, S, be)
  check('every client gets its settings as a StructureBlock actor', val(a, 'id') === 'StructureBlock' && val(a, 'structureName') === 'bot:first' && val(a, 'data') === 1 && val(a, 'xStructureSize') === 3
    && val(a, 'yStructureSize') === 2 && val(a, 'yStructureOffset') === 1 && val(a, 'integrity') === 50 && val(a, 'mirror') === 1 && val(a, 'rotation') === 1 && val(a, 'showBoundingBox') === 1, short(a))

  // ---- the screen opens for the operator only ----
  let co = count(op, 'container_open')
  use(op, S); await sleep(600)
  let o = opened(op, S, co)
  check('tapping it opens the structure block screen (ContainerOpen, structure editor)', o.length === 1 && o[0].window_type === 'structure_editor', short(since(op, 'container_open', co)))
  co = count(guest, 'container_open')
  use(guest, S); await sleep(600)
  check('a player who is no operator gets no screen', !opened(guest, S, co).length, short(opened(guest, S, co)))

  // ---- the screen's packet sets the fields; Save keeps the box ----
  update(guest, S, 2, 'bot:hacked', {}, false); await sleep(500)
  r = await run(`/data get block ${x} ${y} ${z} name`, 500)
  check('their packet changes nothing', r.some(t => t.includes('bot:first')), short(r))
  await run(`/setblock ${x} ${y + 1} ${z} gold_block`); await run(`/setblock ${x + 1} ${y + 2} ${z + 1} glass`)
  op.got.text = []; be = count(op, 'block_entity_data')
  update(op, S, 1, 'bot:bhut', { size: { x: 2, y: 2, z: 2 } }, true); await sleep(900)
  check('Save answers that the structure is saved', said(op, /Structure saved as 'bot:bhut'/), short(op.got.text))
  a = actor(op, S, be)
  check('and the block shows the new settings', val(a, 'structureName') === 'bot:bhut' && val(a, 'data') === 1 && val(a, 'xStructureSize') === 2 && val(a, 'dataField') === 'note' && val(a, 'integrity') === 100, short(a))
  r = await run(`/data get block ${x} ${y} ${z} mode`, 500)
  check('the Java data holds the same mode', r.some(t => t.includes('SAVE')), short(r))

  // ---- is this structure saved? ----
  let rs = count(op, 'structure_template_data_export_response')
  ask(op, 'bot:bhut', 'query_saved_structure'); await sleep(500)
  let resp = since(op, 'structure_template_data_export_response', rs).pop()
  const size = resp && resp.nbt && resp.nbt.value && resp.nbt.value.size && resp.nbt.value.size.value && resp.nbt.value.size.value.value
  check('the screen is told a saved structure exists, with its size', resp && resp.success === true && resp.response_type === 'query' && short(size) === short([2, 2, 2]), short(resp))
  rs = count(op, 'structure_template_data_export_response')
  ask(op, 'bot:nothing', 'query_saved_structure'); await sleep(500)
  resp = since(op, 'structure_template_data_export_response', rs).pop()
  check('and that an unknown one does not', resp && resp.success === false, short(resp))
  rs = count(guest, 'structure_template_data_export_response')
  ask(guest, 'bot:bhut', 'query_saved_structure'); await sleep(500)
  resp = since(guest, 'structure_template_data_export_response', rs).pop()
  check('a player who is no operator learns nothing', resp && resp.success === false, short(resp))

  // ---- Load places it ----
  await run(`/setblock ${L.x} ${L.y} ${L.z} structure_block[mode=load]`)
  op.got.text = []
  let ub = count(op, 'update_block')
  update(op, L, 2, 'bot:bhut', { size: { x: 2, y: 2, z: 2 } }, true); await sleep(900)
  check('Load answers that the structure is loaded', said(op, /Structure loaded from 'bot:bhut'/), short(op.got.text))
  check('and its blocks appear', since(op, 'update_block', ub).some(p => at(p.position, { x: L.x, y: L.y + 1, z: L.z })) && since(op, 'update_block', ub).some(p => at(p.position, { x: L.x + 1, y: L.y + 2, z: L.z + 1 })),
    short(since(op, 'update_block', ub).map(p => p.position).slice(0, 8)))
  r = await run(`/execute if block ${L.x} ${L.y + 1} ${L.z} gold_block`, 500)
  check('the gold block is there', r.some(t => t.includes('Test passed')), short(r))
  op.got.text = []
  update(op, L, 2, 'bot:nothing', {}, true); await sleep(600)
  check('Load says when there is no such structure', said(op, /is not available/), short(op.got.text))

  // ---- jigsaw blocks ----
  be = count(op, 'block_entity_data')
  await run(`/setblock ${J.x} ${J.y} ${J.z} jigsaw[orientation=east_up]{name:"bot:plug",target:"bot:socket",pool:"minecraft:village/plains/houses",final_state:"minecraft:stone",joint:"aligned"}`, 600)
  a = actor(op, J, be)
  check('a jigsaw is sent as a JigsawBlock actor', val(a, 'id') === 'JigsawBlock' && val(a, 'name') === 'bot:plug' && val(a, 'target') === 'bot:socket' && val(a, 'target_pool') === 'minecraft:village/plains/houses'
    && val(a, 'final_state') === 'minecraft:stone' && val(a, 'joint') === 'aligned', short(a))
  co = count(op, 'container_open')
  use(op, J); await sleep(600)
  o = opened(op, J, co)
  check('tapping it opens the jigsaw editor', o.length === 1 && o[0].window_type === 'jigsaw_editor', short(since(op, 'container_open', co)))
  const s = v => ({ type: 'string', value: v }), i = v => ({ type: 'int', value: v })
  const edited = name => ({ position: J, nbt: { type: 'compound', name: '', value: { id: s('JigsawBlock'), x: i(J.x), y: i(J.y), z: i(J.z), name: s(name), target: s('bot:other'), target_pool: s('minecraft:empty'), final_state: s('minecraft:air'), joint: s('rollable') } } })
  guest.queue('block_entity_data', edited('bot:hacked')); await sleep(500)
  r = await run(`/data get block ${J.x} ${J.y} ${J.z} name`, 500)
  check("a player who is no operator cannot change a jigsaw", r.some(t => t.includes('bot:plug')), short(r))
  op.queue('block_entity_data', edited('bot:renamed')); await sleep(600)
  r = await run(`/data get block ${J.x} ${J.y} ${J.z}`, 500)
  check("the jigsaw editor's fields reach the block", r.some(t => t.includes('bot:renamed') && t.includes('bot:other') && t.includes('rollable')), short(r))

  await run(`/fill ${x - 1} ${y} ${z - 2} ${x + 5} ${y + 3} ${z + 9} air`)
  let fails = 0
  for (const [name, ok, detail] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + name + (ok ? '' : '  ' + detail)); if (!ok) fails++ }
  console.log(`${results.length - fails}/${results.length} passed`)
  op.disconnect(); guest.disconnect(); setTimeout(() => process.exit(fails ? 1 : 0), 300)
}
main()
