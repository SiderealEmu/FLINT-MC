// Bedrock redstone check against a creative-mode Flint: a lever, redstone wire and a lamp
// placed in a row; pulling the lever changes the wire and lights the lamp (block updates)
// with Bedrock's "power.on" sound; pulling it back puts the lamp out after its delay
// (the lamp returns to its first block); a note block tuned with a click plays Bedrock's
// "note" sound ((instrument << 8) | note) and its particle block event (bedrock-protocol
// names block event type 1 "change_state": it is the instrument here); a piston pushing
// stone, its arm drawn from PistonArm block actor data; a dispenser firing; tripwire hooks
// attaching across string; a water bucket poured and picked up again; flint and steel
// lighting a fire on netherrack and a nether portal in an obsidian frame.
// usage: node bredstone.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Wirer', raknetBackend: 'jsp-raknet', version: '1.26.70' })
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
  const bx = Math.floor(sg.x) + 1, by = Math.round(sg.y - 1.62), bz = Math.floor(sg.z) + 2
  const use = (x, y, z) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  let held = 0
  const place = async (name, x, y, z = bz) => {
    if (held) await request([{ type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('hotbar', 0, held) }])
    held = await pick(name, 1, 0)
    use(x, y - 1, z); await sleep(300)
  }
  const at = (x, y) => p => p.position.x === x && p.position.y === y && p.position.z === bz
  const last = (x, y, n) => { const u = since('update_block', n || 0).filter(at(x, y)); return u.length ? u[u.length - 1].block_runtime_id : null }

  const L = bx, W = bx + 1, M = bx + 2
  await place('minecraft:lever', L, by)
  await place('minecraft:redstone_lamp', M, by)
  const lampOff = last(M, by)
  check('the lamp was placed', lampOff !== null, short(since('update_block', 0).slice(-3)))
  await place('minecraft:redstone', W, by)
  const wireOff = last(W, by)
  check('the wire was placed', wireOff !== null)

  let n = count('update_block'), snd = count('level_sound_event')
  use(L, by, bz); await sleep(500)
  check('pulling the lever changed the lever', last(L, by, n) !== null, short(since('update_block', n)))
  const wireOn = last(W, by, n)
  check('the wire powered up (its block changed)', wireOn !== null && wireOn !== wireOff, short([wireOff, wireOn]))
  const lampOn = last(M, by, n)
  check('the lamp lit (its block changed)', lampOn !== null && lampOn !== lampOff, short([lampOff, lampOn]))
  const s1 = since('level_sound_event', snd)
  check('Bedrock heard the lever click (power.on)', s1.some(p => p.sound_id === 'power.on'), short(s1))

  n = count('update_block'); snd = count('level_sound_event')
  use(L, by, bz); await sleep(80)
  const early = last(M, by, n)
  check('the lamp stays lit for a moment after the lever is pulled back', early === null, short(early))
  await sleep(500)
  check('then the lamp goes out (back to its first block)', last(M, by, n) === lampOff, short([lampOff, last(M, by, n)]))
  check('and the wire too', last(W, by, n) === wireOff, short([wireOff, last(W, by, n)]))
  const s2 = since('level_sound_event', snd)
  check('Bedrock heard the lever click back (power.off)', s2.some(p => p.sound_id === 'power.off'), short(s2))

  const N = bx + 4
  await place('minecraft:stone', N, by)
  await place('minecraft:noteblock', N, by + 1)
  snd = count('level_sound_event'); const ev = count('block_event')
  use(N, by + 1, bz); await sleep(400)
  const notes = since('level_sound_event', snd).filter(p => p.sound_id === 'note')
  check('the tuned note block played a bass drum, note 1', notes.some(p => p.extra_data === ((1 << 8) | 1)), short(since('level_sound_event', snd)))
  const evs = since('block_event', ev).filter(p => p.position.x === N && p.position.y === by + 1)
  check('with its note particle (block event: instrument 1, note 1)', evs.some(p => (p.type === 1 || p.type === 'change_state') && p.data === 1), short(since('block_event', ev)))

  // A piston faces the player who placed it (north here); a lever beside it pushes the
  // stone in front of it one block further north.
  const PX = bx - 2, PZ = bz + 2
  await place('minecraft:piston', PX, by, PZ)
  await place('minecraft:stone', PX, by, PZ - 1)
  await place('minecraft:lever', PX + 1, by, PZ)
  const arm = n => since('block_entity_data', n).filter(p => p.position.x === PX && p.position.y === by && p.position.z === PZ && JSON.stringify(p.nbt).includes('PistonArm')).map(p => p.nbt.value)
  let be = count('block_entity_data'); n = count('update_block'); snd = count('level_sound_event')
  use(PX + 1, by, PZ); await sleep(600)
  let states = arm(be).map(v => v.State.value)
  check('the piston arm animates out (PistonArm state 1, then 2)', states.includes(1) && states[states.length - 1] === 2, short(arm(be)))
  const moved = since('update_block', n).filter(p => p.position.x === PX && p.position.y === by && p.position.z === PZ - 2)
  check('the stone moved one block', moved.length > 0, short(since('update_block', n)))
  check('Bedrock heard the piston (piston.out)', since('level_sound_event', snd).some(p => p.sound_id === 'piston.out'), short(since('level_sound_event', snd)))
  be = count('block_entity_data'); n = count('update_block')
  use(PX + 1, by, PZ); await sleep(600)
  states = arm(be).map(v => v.State.value)
  check('and back in (state 3, then 0)', states.includes(3) && states[states.length - 1] === 0, short(arm(be)))

  // A dispenser (facing the player, north) with cobblestone in it fires when its lever is
  // pulled: the click, the smoke out of its north face and one item flying out.
  const DX = bx - 5, DZ = bz + 2
  await place('minecraft:dispenser', DX, by, DZ)
  await place('minecraft:lever', DX + 1, by, DZ)
  const cob = await pick('minecraft:cobblestone', 3, 1)
  let o = count('container_open')
  use(DX, by, DZ); await sleep(400)
  const win = since('container_open', o).find(p => p.window_type === 'dispenser')
  check('the dispenser opened', win, short(since('container_open', o)))
  const r = await request([{ type_id: 'place', legacy_type_id: 1, count: 3, source: slot('hotbar', 1, cob), destination: slot('container', 0, 0) }])
  check('cobblestone put into the dispenser', r && r.status === 'ok', short(r))
  if (win) { c.queue('container_close', { window_id: win.window_id, window_type: win.window_type, server: false }); await sleep(300) }
  const le = count('level_event'), items = count('add_item_entity')
  use(DX + 1, by, DZ); await sleep(600)
  const evs2 = since('level_event', le).filter(p => Math.floor(p.position.x) === DX && Math.floor(p.position.z) <= DZ)
  check('Bedrock heard the dispenser click', evs2.some(p => p.event === 'sound_click'), short(since('level_event', le)))
  check('and saw smoke out of its north face', evs2.some(p => p.event === 'particle_shoot' && p.data === 1), short(evs2))
  const flew = since('add_item_entity', items).filter(p => p.item && p.item.network_id === ids['minecraft:cobblestone'])
  check('one cobblestone flew out', flew.length === 1, short(since('add_item_entity', items)))

  // Tripwire: two hooks on walls facing each other along x, two blocks north of the
  // player, string between them; the second hook attaches both (Bedrock's "attach" sound)
  // and the string changes.
  const TX = bx - 3, TZ = bz - 4
  await place('minecraft:stone', TX - 1, by, TZ)
  await place('minecraft:stone', TX + 5, by, TZ)
  await place('minecraft:tripwire_hook', TX, by, TZ)
  for (let i = 1; i <= 3; i++) await place('minecraft:string', TX + i, by, TZ)
  const tn = count('update_block'), ts = count('level_sound_event')
  await place('minecraft:tripwire_hook', TX + 4, by, TZ)
  await sleep(300)
  const att = since('level_sound_event', ts).filter(p => p.sound_id === 'attach')
  check('the hooks attach with Bedrock\'s attach sound', att.length >= 1, short(since('level_sound_event', ts)))
  const strUps = since('update_block', tn).filter(p => p.position.z === TZ && p.position.y === by && p.position.x > TX && p.position.x < TX + 4)
  check('and the string between them changed (attached)', new Set(strUps.map(p => p.position.x)).size === 3, short(strUps))

  // Buckets: the client clicks the top of the ground to pour water (it spreads), then
  // clicks the water itself with an empty bucket. Creative players keep their bucket and
  // get a water bucket in their inventory. Ids are Bedrock's block state hashes.
  const AIR = -604749536, WATER = 1211861802
  const QX = bx + 2, QZ = bz + 3
  const atQ = (x, z, k) => since('update_block', k).filter(p => p.position.x === x && p.position.y === by && p.position.z === z).map(p => p.block_runtime_id)
  const heldNow = () => {
    const u = (got.inventory_slot || []).filter(p => (p.window_id === 'inventory' || p.window_id === 0) && p.slot === 0)
    const it = u.length && u[u.length - 1].item
    return it && it.stack_id ? it.stack_id : held
  }
  if (held) await request([{ type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('hotbar', 0, heldNow()) }])
  held = await pick('minecraft:water_bucket', 1, 0)
  n = count('update_block'); snd = count('level_sound_event')
  use(QX, by - 1, QZ); await sleep(700)
  check('pouring a water bucket made a water source', atQ(QX, QZ, n)[0] === WATER, short(atQ(QX, QZ, n)))
  check('which spread', atQ(QX + 1, QZ, n).length > 0 && atQ(QX - 1, QZ, n).length > 0, short(since('update_block', n).slice(0, 6)))
  check('with Bedrock\'s bucket.empty.water sound', since('level_sound_event', snd).some(p => p.sound_id === 'bucket.empty.water'), short(since('level_sound_event', snd)))
  await request([{ type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('hotbar', 0, heldNow()) }])
  held = await pick('minecraft:bucket', 1, 0)
  n = count('update_block'); snd = count('level_sound_event')
  const inv = (got.inventory_slot || []).length, invc = (got.inventory_content || []).length
  use(QX, by, QZ); await sleep(500)
  check('an empty bucket took the source back (air)', atQ(QX, QZ, n)[0] === AIR, short(atQ(QX, QZ, n)))
  check('with Bedrock\'s bucket.fill.water sound', since('level_sound_event', snd).some(p => p.sound_id === 'bucket.fill.water'), short(since('level_sound_event', snd)))
  const wb = ids['minecraft:water_bucket']
  const gotWb = since('inventory_slot', inv).some(p => p.item && p.item.network_id === wb) ||
    since('inventory_content', invc).some(p => (p.input || []).some(i => i.network_id === wb))
  check('and a water bucket appeared in the inventory', gotWb, short(since('inventory_slot', inv)))

  // Fire: flint and steel on netherrack lights a fire on top (age 0) with Bedrock's ignite
  // sound (Bedrock fire also has minecraft:connection_* states, all 0 here); inside an
  // obsidian frame it lights a nether portal (Bedrock's "portal").
  const FIRE = -277486115, PORTAL_X = 751032985
  const FX = bx + 2, FZ = bz - 6
  const atF = (x, y, z, k) => since('update_block', k).filter(p => p.position.x === x && p.position.y === y && p.position.z === z).map(p => p.block_runtime_id)
  const hold = async name => {
    await request([{ type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('hotbar', 0, heldNow()) }])
    held = await pick(name, 1, 0)
  }
  await hold('minecraft:netherrack')
  use(FX, by - 1, FZ); await sleep(300)
  await hold('minecraft:flint_and_steel')
  n = count('update_block'); snd = count('level_sound_event')
  use(FX, by, FZ); await sleep(500)
  check('flint and steel lit a fire on the netherrack', atF(FX, by + 1, FZ, n)[0] === FIRE, short(atF(FX, by + 1, FZ, n)))
  check('with Bedrock\'s ignite sound', since('level_sound_event', snd).some(p => p.sound_id === 'ignite'), short(since('level_sound_event', snd)))
  // An obsidian frame along x, 2 wide and 3 tall inside: columns first, then the top
  // middle blocks against the columns' sides.
  const OX = bx - 3, OZ = bz - 7
  await hold('minecraft:obsidian')
  for (const dx of [0, 1, 2, 3]) { use(OX + dx, by - 1, OZ); await sleep(120) }
  for (const dx of [0, 3]) for (let dy = 0; dy < 4; dy++) { use(OX + dx, by + dy, OZ); await sleep(120) }
  const side = (x, y, z, face) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  side(OX, by + 4, OZ, 5); await sleep(150)
  side(OX + 3, by + 4, OZ, 4); await sleep(150)
  await hold('minecraft:flint_and_steel')
  n = count('update_block')
  use(OX + 1, by, OZ); await sleep(600)
  const inside = [[1, 1], [2, 1], [1, 2], [2, 2], [1, 3], [2, 3]].map(([dx, dy]) => atF(OX + dx, by + dy, OZ, n).slice(-1)[0])
  check('flint and steel inside an obsidian frame lit a nether portal', inside.every(v => v === PORTAL_X), short(inside))
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('TIMEOUT'); finish() }, 50000)
