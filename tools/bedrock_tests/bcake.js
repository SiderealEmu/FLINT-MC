// Bedrock check of cake, candle cake, composters and flower pots against a creative-mode
// Flint: a click eats a slice of cake, a candle goes on a whole cake, is lit, pinched out and
// dropped when the cake is eaten; pies fill a composter with Bedrock's sounds and particles,
// it ripens and gives bone meal; a plant goes into a flower pot as the pot's block actor
// (with the block sent again after it, so the client draws it) and comes out again; and a
// client that joins afterwards finds the potted plant in its chunks.
// usage: node bcake.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 500) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

// A block state's network id: the FNV-1a hash of its NBT (name, then states in key order).
function blockId(name, states) {
  const str = s => { const b = Buffer.from(s); const l = Buffer.alloc(2); l.writeUInt16LE(b.length); return Buffer.concat([l, b]) }
  const parts = [Buffer.from([0x0a, 0, 0, 0x08]), str('name'), str(name), Buffer.from([0x0a]), str('states')]
  for (const k of Object.keys(states).sort()) {
    const v = states[k]
    if (v.byte !== undefined) parts.push(Buffer.from([1]), str(k), Buffer.from([v.byte]))
    else { const b = Buffer.alloc(4); b.writeInt32LE(v.int); parts.push(Buffer.from([3]), str(k), b) }
  }
  parts.push(Buffer.from([0, 0]))
  let h = 0x811c9dc5
  for (const b of Buffer.concat(parts)) { h ^= b; h = Math.imul(h, 0x01000193) >>> 0 }
  return h
}
const cake = n => blockId('minecraft:cake', { bite_counter: { int: n } })
const candleCake = lit => blockId('minecraft:red_candle_cake', { lit: { byte: lit } })
const composter = n => blockId('minecraft:composter', { composter_fill_level: { int: n } })
const flowerPot = blockId('minecraft:flower_pot', { update_bit: { byte: 0 } })

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Baker', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
const log = []      // every packet in order, to see what follows what
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params); log.push([d.data.name, d.data.params]) })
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
const val = (a, ...path) => { let v = a && a.nbt && a.nbt.value; for (const k of path) v = v && v[k] && v[k].value; return v }
const str = s => ({ type: 'string', value: s })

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
  const use = (x, y, z, face, cy) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: face === undefined ? 1 : face, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: cy === undefined ? 0.4 : cy, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  let held = 0
  const hold = async (name) => {
    if (held) await request([{ type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('hotbar', 0, held) }])
    held = name ? await pick(name, 1, 0) : 0
  }
  const at = (p, x, y, z) => p.position.x === x && p.position.y === y && p.position.z === z
  const actor = (n, x, y, z) => since('block_entity_data', n).filter(p => at(p, x, y, z)).pop()
  // The block last sent for a position since packet number n of update_block.
  const block = (n, x, y, z) => { const u = since('update_block', n).filter(p => at(p, x, y, z)).pop(); return u ? u.block_runtime_id >>> 0 : undefined }
  const sounds = n => since('level_sound_event', n).map(p => p.sound_id)
  const place = async (item, x, y, z) => { await hold(item); use(x, y - 1, z, 1); await sleep(400) }

  // ---- cake ----
  let upd = count('update_block')
  await place('minecraft:cake', bx, by, bz)
  check('a cake was placed', block(upd, bx, by, bz) === cake(0), short(since('update_block', upd)))
  await hold(null)
  upd = count('update_block'); let snd = count('level_sound_event')
  use(bx, by, bz, 1); await sleep(400)
  check('a click eats a slice', block(upd, bx, by, bz) === cake(1), short(since('update_block', upd)))
  check('with a burp', sounds(snd).includes('burp'), short(sounds(snd)))
  for (let i = 0; i < 5; i++) { use(bx, by, bz, 1); await sleep(250) }
  check('six slices leave the last one', block(upd, bx, by, bz) === cake(6), short(since('update_block', upd).slice(-2)))
  upd = count('update_block')
  use(bx, by, bz, 1); await sleep(400)
  const air = blockId('minecraft:air', {})
  check('and the seventh click eats the cake up', block(upd, bx, by, bz) === air, short(since('update_block', upd)))

  // ---- candle cake ----
  const kx = bx + 2
  await place('minecraft:cake', kx, by, bz)
  await hold('minecraft:red_candle')
  upd = count('update_block'); snd = count('level_sound_event')
  use(kx, by, bz, 1); await sleep(400)
  check('a candle goes on a whole cake', block(upd, kx, by, bz) === candleCake(0), short(since('update_block', upd)))
  check('with its sound', sounds(snd).includes('cake.add_candle'), short(sounds(snd)))
  await hold('minecraft:flint_and_steel')
  upd = count('update_block')
  use(kx, by, bz, 1); await sleep(400)
  check('flint and steel lights the candle', block(upd, kx, by, bz) === candleCake(1), short(since('update_block', upd)))
  await hold(null)
  upd = count('update_block'); snd = count('level_sound_event')
  use(kx, by, bz, 1, 0.9); await sleep(400)
  check('an empty hand on the candle pinches it out', block(upd, kx, by, bz) === candleCake(0), short(since('update_block', upd)))
  check('with its sound', sounds(snd).includes('extinguish.candle'), short(sounds(snd)))
  upd = count('update_block'); let ents = count('add_item_entity')
  use(kx, by, bz, 1, 0.9); await sleep(400)
  check('unlit, the click eats: a cake with one bite is left', block(upd, kx, by, bz) === cake(1), short(since('update_block', upd)))
  let drop = since('add_item_entity', ents).pop()
  check('and the candle drops', drop && drop.item.network_id === ids['minecraft:red_candle'], short(since('add_item_entity', ents)))

  // ---- composter ----
  const px = bx - 2
  upd = count('update_block')
  await place('minecraft:composter', px, by, bz)
  check('a composter was placed', block(upd, px, by, bz) === composter(0), short(since('update_block', upd)))
  await hold('minecraft:pumpkin_pie')
  snd = count('level_sound_event'); let lev = count('level_event')
  const levels = []
  for (let i = 0; i < 7; i++) {
    upd = count('update_block')
    use(px, by, bz, 1); await sleep(250)
    levels.push(block(upd, px, by, bz))
  }
  check('seven pies fill it layer by layer', levels.every((l, i) => l === composter(i + 1)), short(levels))
  check('each with the fill sound and particles', sounds(snd).filter(s => s === 'block.composter.fill_success').length === 7 && since('level_event', lev).filter(p => p.event === 'particle_crop_growth' || p.event === 2005).length === 7,
    short([sounds(snd), since('level_event', lev).map(p => p.event)]))
  upd = count('update_block'); snd = count('level_sound_event')
  await sleep(1500)
  check('a second later it is ripe', block(upd, px, by, bz) === composter(8), short(since('update_block', upd)))
  check('with its sound', sounds(snd).includes('block.composter.ready'), short(sounds(snd)))
  await hold(null)
  upd = count('update_block'); snd = count('level_sound_event'); ents = count('add_item_entity')
  use(px, by, bz, 1); await sleep(400)
  check('a click empties it', block(upd, px, by, bz) === composter(0), short(since('update_block', upd)))
  drop = since('add_item_entity', ents).pop()
  check('bone meal pops out with a sound', drop && drop.item.network_id === ids['minecraft:bone_meal'] && sounds(snd).includes('block.composter.empty'), short([since('add_item_entity', ents), sounds(snd)]))

  // ---- flower pot ----
  const fz = bz + 2
  let be = count('block_entity_data')
  await place('minecraft:flower_pot', bx, by, fz)
  let a = actor(be, bx, by, fz)
  check('an empty flower pot has a FlowerPot actor with no plant', val(a, 'id') === 'FlowerPot' && val(a, 'PlantBlock') === undefined, short(a))
  await hold('minecraft:poppy')
  let from = log.length
  use(bx, by, fz, 1); await sleep(500)
  // What Bedrock needs to draw the plant: the block, the actor that names the plant, and the block again.
  const seq = log.slice(from).filter(([n, p]) => (n === 'update_block' || n === 'block_entity_data') && at(p, bx, by, fz))
  a = seq.filter(([n]) => n === 'block_entity_data').map(([, p]) => p).pop()
  check('a poppy in the pot is the plant of its block actor', val(a, 'id') === 'FlowerPot' && val(a, 'PlantBlock', 'name') === 'minecraft:poppy', short(a))
  const names = seq.map(([n]) => n)
  const ai = names.lastIndexOf('block_entity_data')
  check('with the block sent before and again after the actor', ai > 0 && names[ai - 1] === 'update_block' && names[ai + 1] === 'update_block' && seq.filter(([n]) => n === 'update_block').every(([, p]) => (p.block_runtime_id >>> 0) === flowerPot), short(names))
  await hold('minecraft:stick')
  be = count('block_entity_data')
  use(bx, by, fz, 1); await sleep(500)
  a = actor(be, bx, by, fz)
  check('a click with anything else takes the plant out', val(a, 'id') === 'FlowerPot' && val(a, 'PlantBlock') === undefined, short(a))
  await hold('minecraft:oak_sapling')
  be = count('block_entity_data')
  use(bx, by, fz, 1); await sleep(500)
  a = actor(be, bx, by, fz)
  check('a sapling is potted with its Bedrock block state', val(a, 'PlantBlock', 'name') === 'minecraft:oak_sapling' && val(a, 'PlantBlock', 'states', 'age_bit') === 0, short(a))

  // ---- a client that joins later reads the plant out of its chunk ----
  const late = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'LateGuest', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  const chunks = []
  late.on('packet', d => { if (d.data.name === 'level_chunk') chunks.push(Buffer.from(d.data.params.payload)) })
  late.on('error', () => {})
  await new Promise(r => { late.once('spawn', r); setTimeout(r, 10000) })
  await sleep(1500)
  check('a client that joins later finds the potted sapling in its chunks', chunks.some(p => p.includes('FlowerPot') && p.includes('minecraft:oak_sapling')), `${chunks.length} chunks`)
  late.disconnect()
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('TIMEOUT'); finish() }, 90000)
