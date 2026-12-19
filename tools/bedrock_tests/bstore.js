// Bedrock storage check against a creative-mode Flint: a chest opens with its lid event and
// sound, items move in and out with item stack requests, a second chest pairs with the first
// (block actor data) into one 54-slot screen, and barrels, ender chests, shulker boxes,
// hoppers, dispensers and droppers open as the right container types.
// usage: node bstore.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Hoarder', raknetBackend: 'jsp-raknet', version: '1.26.70' })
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

  // ---- a chest ----
  await place('minecraft:chest', bx)
  let ev = count('block_event'), snd = count('level_sound_event'), inv = count('inventory_content')
  let o = await open(bx, 'container')
  check('chest opened as a container screen', o, short(got.container_open))
  if (!o) return finish()
  const content = since('inventory_content', inv).find(p => p.window_id === o.window_id)
  check('chest contents sent (27 slots)', content && content.input.length === 27, short(content && content.input.length))
  check('lid opened (block event, chest state 1)', since('block_event', ev).some(p => p.position.x === bx && p.data === 1), short(since('block_event', ev)))
  check('chest open sound', since('level_sound_event', snd).some(p => p.sound_id === 'ChestOpen' || p.sound_id === 'chest.open'), short(since('level_sound_event', snd).map(p => p.sound_id)))
  const dirtId = await pick('minecraft:dirt', 64, 1)
  let r = await request([{ type_id: 'place', legacy_type_id: 1, count: 64, source: slot('hotbar', 1, dirtId), destination: slot('container', 0, 0) }])
  const inChest = slotOf(r, 'container', 0)
  check('64 dirt placed into the chest', r && r.status === 'ok' && inChest && inChest.count === 64, short(r))
  r = await request([{ type_id: 'take', legacy_type_id: 0, count: 10, source: slot('container', 0, inChest && inChest.item_stack_id), destination: slot('hotbar', 2, 0) }])
  check('10 taken back out', r && r.status === 'ok' && slotOf(r, 'container', 0) && slotOf(r, 'container', 0).count === 54 && slotOf(r, 'hotbar', 2).count === 10, short(r))
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('container', 5, 0), destination: slot('hotbar', 3, 0) }])
  check('taking from an empty chest slot is refused', r && r.status !== 'ok', short(r))
  ev = count('block_event'); snd = count('level_sound_event')
  await close(o)
  check('lid closed (chest state 0)', since('block_event', ev).some(p => p.position.x === bx && p.data === 0), short(since('block_event', ev)))
  check('chest close sound', since('level_sound_event', snd).some(p => /chest.?clos/i.test(p.sound_id)), short(since('level_sound_event', snd).map(p => p.sound_id)))

  // ---- a second chest pairs with the first ----
  let bad = count('block_entity_data')
  await place('minecraft:chest', bx + 1)
  const pairs = since('block_entity_data', bad).map(p => p.nbt && p.nbt.value)
  const paired = pairs.filter(v => v && v.pairx)
  check('both halves told their partner (block actor data with pairx/pairz)', paired.length >= 2, short(pairs))
  inv = count('inventory_content')
  o = await open(bx, 'container')
  const dbl = o && since('inventory_content', inv).find(p => p.window_id === o.window_id)
  check('double chest sends 54 slots', dbl && dbl.input.length === 54, short(dbl && dbl.input.length))
  const dirtAt = dbl ? dbl.input.findIndex(s => s.network_id === ids['minecraft:dirt']) : -1
  check("the first chest's dirt is in the second half (the right chest comes first)", dirtAt === 27 && dbl.input[27].count === 54, `${dirtAt}`)
  if (o) await close(o)

  // ---- barrel, ender chest, shulker box ----
  await place('minecraft:barrel', bx + 3)
  o = await open(bx + 3, 'container')
  check('barrel opened as a container screen', o, short(since('container_open', 0).slice(-1)))
  if (o) {
    const id = await pick('minecraft:dirt', 3, 4)
    r = await request([{ type_id: 'place', legacy_type_id: 1, count: 3, source: slot('hotbar', 4, id), destination: slot('barrel', 7, 0) }])
    check('items go into the barrel (barrel container)', r && r.status === 'ok' && slotOf(r, 'barrel', 7) && slotOf(r, 'barrel', 7).count === 3, short(r))
    await close(o)
  }
  await place('minecraft:ender_chest', bx + 5)
  o = await open(bx + 5, 'container')
  check('ender chest opened', o)
  if (o) {
    const id = await pick('minecraft:diamond', 1, 5)
    r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 5, id), destination: slot('container', 0, 0) }])
    check('a diamond goes into the ender chest', r && r.status === 'ok', short(r))
    await close(o)
  }
  await place('minecraft:red_shulker_box', bx + 7)
  o = await open(bx + 7, 'container')
  check('shulker box opened', o)
  if (o) {
    const box = await pick('minecraft:red_shulker_box', 1, 6)
    r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 6, box), destination: slot('shulker', 0, 0) }])
    check('a shulker box does not go into a shulker box', r && r.status !== 'ok', short(r))
    const id = await pick('minecraft:dirt', 2, 7)
    r = await request([{ type_id: 'place', legacy_type_id: 1, count: 2, source: slot('hotbar', 7, id), destination: slot('shulker', 0, 0) }])
    check('dirt does (shulker container)', r && r.status === 'ok' && slotOf(r, 'shulker', 0) && slotOf(r, 'shulker', 0).count === 2, short(r))
    await close(o)
  }
  for (const [name, x, type, n] of [['minecraft:hopper', bx - 2, 'hopper', 5], ['minecraft:dispenser', bx - 4, 'dispenser', 9], ['minecraft:dropper', bx - 6, 'dropper', 9]]) {
    await place(name, x)
    inv = count('inventory_content')
    o = await open(x, type)
    const cnt = o && since('inventory_content', inv).find(p => p.window_id === o.window_id)
    check(`${name.slice(10)} opened (${type}, ${n} slots)`, o && cnt && cnt.input.length === n, short([cnt && cnt.input.length, since('container_open', 0).slice(-1)]))
    if (o) await close(o)
  }
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('TIMEOUT'); finish() }, 40000)
