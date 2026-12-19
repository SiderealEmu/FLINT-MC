// Bedrock furnace and brewing stand check against a creative-mode Flint: blast furnaces,
// furnaces and brewing stands open as the right screens, item stack requests use their slot
// names (furnace_ingredient, furnace_fuel, furnace_output, brewing_input/result/fuel), fuel
// burns and progress bars arrive as container_set_data in Bedrock's scales, the output
// slot fills, taking it pops experience, and a brew turns water bottles awkward.
// usage: node bfurnace.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Smelter', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })

let reqId = -1
const responses = () => (got.item_stack_response || []).flatMap(p => p.responses)
async function request(actions) {
  const id = reqId; reqId -= 2
  c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
  for (let i = 0; i < 40; i++) {
    const r = responses().find(r => r.request_id === id)
    if (r) return r
    await sleep(25)
  }
  return null
}
function slotOf(r, container, index) {
  const g = r && r.containers && r.containers.find(g => g.slot_type.container_id === container)
  return g && g.slots.find(s => s.slot === index)
}
const since = (name, n) => (got[name] || []).slice(n)
const count = name => (got[name] || []).length

c.once('spawn', async () => {
  await sleep(1500)
  const reg = got.item_registry && got.item_registry[0]
  const ids = {}
  for (const e of (reg && reg.itemstates) || []) ids[e.name] = e.runtime_id
  const creative = got.creative_content[0].items
  const pick = async (name, n, hotbar) => {
    const e = creative.find(x => x.item.network_id === ids[name])
    if (!e) { check(`${name} in the creative inventory`, false); return 0 }
    const r = await request([{ type_id: 'craft_creative', legacy_type_id: 12, item_id: e.entry_id, times_crafted: 1 },
      { type_id: 'take', legacy_type_id: 0, count: n, source: slot('creative_output', 50, 0), destination: slot('hotbar', hotbar, 0) }])
    const s = slotOf(r, 'hotbar', hotbar)
    return s ? s.item_stack_id : 0
  }
  const sg = got.start_game[0].player_position
  const bx = Math.floor(sg.x), by = Math.round(sg.y - 1.62), bz = Math.floor(sg.z) + 2
  const use = (x, y, z) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  let held = 0
  const place = async (name, x) => {
    // Clear hotbar slot 0 (creative players may destroy items), then take the block.
    if (held) await request([{ type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('hotbar', 0, held) }])
    held = await pick(name, 1, 0)
    use(x, by - 1, bz); await sleep(300)
  }
  const open = async (x, type) => {
    const n = count('container_open')
    use(x, by, bz); await sleep(400)
    return since('container_open', n).find(p => p.window_type === type && p.coordinates.x === x)
  }
  const close = async (o) => { c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false }); await sleep(300) }

  // ---- blast furnace: raw gold and coal ----
  const B = bx, F = bx + 2, P = bx + 4
  await place('minecraft:blast_furnace', B)
  let inv = count('inventory_content')
  let o = await open(B, 'blast_furnace')
  check('blast furnace opened (blast_furnace window)', o, short(since('container_open', 0).slice(-1)))
  if (!o) return finish()
  const content = since('inventory_content', inv).find(p => p.window_id === o.window_id)
  check('blast furnace contents sent (3 slots)', content && content.input.length === 3, short(content && content.input.length))
  const gold = await pick('minecraft:raw_gold', 1, 1)
  let r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 1, gold), destination: slot('blast_furnace_ingredient', 0, 0) }])
  check('raw gold placed into blast_furnace_ingredient', r && r.status === 'ok', short(r))
  const dirt = await pick('minecraft:dirt', 1, 2)
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 2, dirt), destination: slot('furnace_fuel', 1, 0) }])
  check('dirt is refused as fuel', r && r.status !== 'ok', short(r))
  await request([{ type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('hotbar', 2, dirt) }])
  const coal = await pick('minecraft:coal', 1, 2)
  let data = count('container_set_data'), upd = count('update_block')
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 2, coal), destination: slot('furnace_fuel', 1, 0) }])
  check('coal placed into furnace_fuel', r && r.status === 'ok', short(r))
  await sleep(700)
  const d = since('container_set_data', data).filter(p => p.window_id === o.window_id)
  const last = k => { const v = d.filter(p => p.property === k).pop(); return v ? v.value : undefined }
  check('lit duration 800 (coal burns half as long here)', last(2) === 800, short(d.slice(0, 6)))
  check('lit time counting down', last(1) > 700 && last(1) < 800, `${last(1)}`)
  check('cooking progress in ticks out of 100', last(0) > 0 && last(0) < 100, `${last(0)}`)
  check('the blast furnace block turned lit', since('update_block', upd).some(p => p.position.x === B), short(since('update_block', upd)))
  let slots = count('inventory_slot')
  await sleep(5000)
  const out = since('inventory_slot', slots).filter(p => p.window_id === o.window_id && p.slot === 2).pop()
  check('five seconds later a gold ingot is in the output', out && out.item.network_id === ids['minecraft:gold_ingot'], short(out))
  const ents = count('add_entity')
  r = await request([{ type_id: 'take', legacy_type_id: 0, count: 1, source: slot('furnace_output', 2, out && out.item.stack_id), destination: slot('hotbar', 3, 0) }])
  check('taken from furnace_output', r && r.status === 'ok' && slotOf(r, 'hotbar', 3) && slotOf(r, 'hotbar', 3).count === 1, short(r))
  await sleep(400)
  check('taking it popped an experience orb', since('add_entity', ents).some(p => /xp_orb|experience_orb/.test(p.entity_type)), short(since('add_entity', ents).map(p => p.entity_type)))
  await close(o)

  // ---- furnace: cooking progress is out of 200 ----
  await place('minecraft:furnace', F)
  o = await open(F, 'furnace')
  check('furnace opened (furnace window)', o)
  if (o) {
    const iron = await pick('minecraft:raw_iron', 1, 4)
    r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 4, iron), destination: slot('furnace_ingredient', 0, 0) }])
    check('raw iron placed into furnace_ingredient', r && r.status === 'ok', short(r))
    const c2 = await pick('minecraft:coal', 1, 5)
    data = count('container_set_data')
    await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 5, c2), destination: slot('furnace_fuel', 1, 0) }])
    await sleep(1600)
    const d2 = since('container_set_data', data).filter(p => p.window_id === o.window_id)
    const t = d2.filter(p => p.property === 0).pop()
    check('furnace lit duration 1600, progress in ticks out of 200', d2.some(p => p.property === 2 && p.value === 1600) && t && t.value > 20 && t.value < 60, short(d2.slice(-4)))
    await close(o)
  }

  // ---- brewing stand: water bottle + nether wart = awkward potion ----
  await place('minecraft:brewing_stand', P)
  inv = count('inventory_content')
  o = await open(P, 'brewing_stand')
  check('brewing stand opened (brewing_stand window)', o)
  if (!o) return finish()
  const bc = since('inventory_content', inv).find(p => p.window_id === o.window_id)
  check('brewing stand contents sent (5 slots)', bc && bc.input.length === 5, short(bc && bc.input.length))
  const water = creative.find(x => x.item.network_id === ids['minecraft:potion'] && !x.item.metadata)
  const wr = await request([{ type_id: 'craft_creative', legacy_type_id: 12, item_id: water.entry_id, times_crafted: 1 },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 6, 0) }])
  const bottle = slotOf(wr, 'hotbar', 6)
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 6, bottle && bottle.item_stack_id), destination: slot('brewing_result', 1, 0) }])
  check('a water bottle placed into brewing_result slot 1', r && r.status === 'ok', short(r))
  const wart = await pick('minecraft:nether_wart', 2, 7)
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 2, source: slot('hotbar', 7, wart), destination: slot('brewing_input', 0, 0) }])
  check('nether wart placed into brewing_input slot 0', r && r.status === 'ok', short(r))
  const powder = await pick('minecraft:blaze_powder', 1, 8)
  data = count('container_set_data'); slots = count('inventory_slot')
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 8, powder), destination: slot('brewing_fuel', 4, 0) }])
  check('blaze powder placed into brewing_fuel slot 4', r && r.status === 'ok', short(r))
  await sleep(700)
  // The fuel total (20) was already sent when the screen opened.
  const d3 = since('container_set_data', 0).filter(p => p.window_id === o.window_id)
  const l3 = k => { const v = d3.filter(p => p.property === k).pop(); return v ? v.value : undefined }
  check('fuel 19 of 20, brewing counts down from 400', l3(1) === 19 && l3(2) === 20 && l3(0) > 370 && l3(0) <= 400, short(d3.slice(0, 6)))
  const snd = count('level_sound_event')
  await sleep(20000)
  const pot = since('inventory_slot', slots).filter(p => p.window_id === o.window_id && p.slot === 1).pop()
  check('twenty seconds later the bottle is an awkward potion (metadata 4)', pot && pot.item.network_id === ids['minecraft:potion'] && pot.item.metadata === 4, short(pot))
  check('brewing sound', since('level_sound_event', snd).some(p => /brew/i.test(p.sound_id)), short(since('level_sound_event', snd).map(p => p.sound_id)))
  await close(o)
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('TIMEOUT'); finish() }, 60000)
