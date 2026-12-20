// Bedrock sign check against a creative-mode Flint: placing a sign opens its editor
// (OpenSign), the text the editor sends back (BlockActorData) reaches the sign's block actor,
// dye colours it, a glow ink sac lights it, an empty hand opens the editor again, honeycomb
// seals it, a hanging sign under a block is a HangingSign actor, and a client that joins
// afterwards reads both texts out of its chunks.
// usage: node bsign.js <port>
//        node bsign.js <port> watch <seconds>   prints the sign actors a Java player's edits send
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const watch = process.argv[3] === 'watch' ? +(process.argv[4] || 20) : 0
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 500) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: watch ? 'SignWatch' : 'Signer', raknetBackend: 'jsp-raknet', version: '1.26.70' })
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
const val = (a, ...path) => { let v = a && a.nbt && a.nbt.value; for (const k of path) v = v && v[k] && v[k].value; return v }
const str = s => ({ type: 'string', value: s })
const signNbt = (id, front, back) => ({ type: 'compound', name: '', value: { id: str(id),
  FrontText: { type: 'compound', value: { Text: str(front) } }, BackText: { type: 'compound', value: { Text: str(back) } } } })

c.once('spawn', async () => {
  await sleep(1500)
  if (watch) {
    await sleep(watch * 1000)
    for (const a of got.block_entity_data || []) {
      if (/Sign$/.test(val(a, 'id') || '')) console.log('SIGN', short({ pos: a.position, id: val(a, 'id'), front: val(a, 'FrontText', 'Text'), back: val(a, 'BackText', 'Text'), color: val(a, 'FrontText', 'SignTextColor'), glow: val(a, 'FrontText', 'IgnoreLighting'), waxed: val(a, 'IsWaxed') }))
    }
    c.disconnect(); setTimeout(() => process.exit(0), 200)
    return
  }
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
  const use = (x, y, z, face) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: face === undefined ? 1 : face, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: 0.5, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  let held = 0
  const hold = async (name) => {
    if (held) await request([{ type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('hotbar', 0, held) }])
    held = name ? await pick(name, 1, 0) : 0
  }
  const at = (p, x, y, z) => p.position.x === x && p.position.y === y && p.position.z === z
  const actor = (n, x, y, z) => since('block_entity_data', n).filter(p => at(p, x, y, z)).pop()
  const opened = (n, x, y, z) => since('open_sign', n).filter(p => at(p, x, y, z))

  // ---- placing and writing ----
  await hold('minecraft:oak_sign')
  let upd = count('update_block'), op = count('open_sign'), be = count('block_entity_data')
  use(bx, by - 1, bz); await sleep(500)
  check('a sign was placed', since('update_block', upd).some(p => at(p, bx, by, bz)), short(since('update_block', upd)))
  let o = opened(op, bx, by, bz)
  check('placing it opens the editor on the front (OpenSign)', o.length === 1 && o[0].is_front === true, short(since('open_sign', op)))
  be = count('block_entity_data')
  c.queue('block_entity_data', { position: { x: bx, y: by, z: bz }, nbt: signNbt('Sign', 'Hello\nBedrock', '') }); await sleep(500)
  let a = actor(be, bx, by, bz)
  check('the text the editor sends is on the sign actor', val(a, 'id') === 'Sign' && val(a, 'FrontText', 'Text') === 'Hello\nBedrock' && val(a, 'BackText', 'Text') === '', short(a))
  check('black, unlit and unwaxed', val(a, 'FrontText', 'SignTextColor') === (0xff000000 | 0) && !val(a, 'FrontText', 'IgnoreLighting') && !val(a, 'IsWaxed'), short(a))
  be = count('block_entity_data')
  c.queue('block_entity_data', { position: { x: bx, y: by, z: bz }, nbt: signNbt('Sign', 'not editing', '') }); await sleep(400)
  check('text sent with no editor open is ignored', !actor(be, bx, by, bz), short(actor(be, bx, by, bz)))

  // ---- dye and glow ink ----
  await hold('minecraft:red_dye')
  be = count('block_entity_data'); let snd = count('play_sound'); op = count('open_sign')
  use(bx, by, bz, 2); await sleep(500)
  a = actor(be, bx, by, bz)
  check('red dye colours the text', val(a, 'FrontText', 'SignTextColor') === (0xffb02e26 | 0) && val(a, 'FrontText', 'Text') === 'Hello\nBedrock', short(a))
  check('with the dye sound and no editor', since('play_sound', snd).some(p => p.name === 'sign.dye.use') && !opened(op, bx, by, bz).length, short(since('play_sound', snd).map(p => p.name)))
  await hold('minecraft:glow_ink_sac')
  be = count('block_entity_data'); snd = count('play_sound')
  use(bx, by, bz, 2); await sleep(500)
  a = actor(be, bx, by, bz)
  check('a glow ink sac lights it', val(a, 'FrontText', 'IgnoreLighting') === 1, short(a))
  check('with the ink sound', since('play_sound', snd).some(p => p.name === 'sign.ink_sac.use'), short(since('play_sound', snd).map(p => p.name)))

  // ---- editing again ----
  await hold(null)
  op = count('open_sign')
  use(bx, by, bz, 2); await sleep(500)
  o = opened(op, bx, by, bz)
  check('an empty hand opens the editor again', o.length === 1 && o[0].is_front === true, short(since('open_sign', op)))
  be = count('block_entity_data')
  c.queue('block_entity_data', { position: { x: bx, y: by, z: bz }, nbt: signNbt('Sign', 'Edited\n\n\nlast', '') }); await sleep(500)
  a = actor(be, bx, by, bz)
  check('and the new text replaces the old, keeping colour and glow', val(a, 'FrontText', 'Text') === 'Edited\n\n\nlast' && val(a, 'FrontText', 'SignTextColor') === (0xffb02e26 | 0) && val(a, 'FrontText', 'IgnoreLighting') === 1, short(a))

  // ---- wax ----
  await hold('minecraft:honeycomb')
  be = count('block_entity_data'); let lse = count('level_sound_event'); let lev = count('level_event')
  use(bx, by, bz, 2); await sleep(500)
  a = actor(be, bx, by, bz)
  check('honeycomb waxes it', val(a, 'IsWaxed') === 1, short(a))
  check('with the wax sound and particles', since('level_sound_event', lse).some(p => p.sound_id === 'copper.wax.on') && since('level_event', lev).some(p => p.event === 'particle_wax_on' || p.event === 2030),
    short([since('level_sound_event', lse).map(p => p.sound_id), since('level_event', lev).map(p => p.event)]))
  await hold(null)
  op = count('open_sign'); lse = count('level_sound_event')
  use(bx, by, bz, 2); await sleep(500)
  check('a waxed sign does not open (fail sound)', !opened(op, bx, by, bz).length && since('level_sound_event', lse).some(p => p.sound_id === 'block.sign.waxed_interact_fail'),
    short([since('open_sign', op), since('level_sound_event', lse).map(p => p.sound_id)]))

  // ---- a hanging sign ----
  const hx = bx + 2
  await hold('minecraft:stone')
  use(hx, by - 1, bz); await sleep(250)          // a pillar two high...
  use(hx, by, bz); await sleep(250)
  use(hx, by + 1, bz, 4); await sleep(250)       // ...and a block out of its top, over air
  await hold('minecraft:oak_hanging_sign')
  upd = count('update_block'); op = count('open_sign')
  use(hx - 1, by + 1, bz, 0); await sleep(500)
  o = opened(op, hx - 1, by, bz)
  check('a hanging sign under a block opens its editor', since('update_block', upd).some(p => at(p, hx - 1, by, bz)) && o.length === 1, short([since('update_block', upd).map(p => p.position), since('open_sign', op)]))
  be = count('block_entity_data')
  c.queue('block_entity_data', { position: { x: hx - 1, y: by, z: bz }, nbt: signNbt('HangingSign', 'Hung', '') }); await sleep(500)
  a = actor(be, hx - 1, by, bz)
  check('and is a HangingSign actor with the text', val(a, 'id') === 'HangingSign' && val(a, 'FrontText', 'Text') === 'Hung', short(a))
  // ---- a client that joins later reads the text out of its chunk ----
  const late = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'SignLate', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  const chunks = []
  late.on('packet', d => { if (d.data.name === 'level_chunk') chunks.push(Buffer.from(d.data.params.payload)) })
  late.on('error', () => {})
  await new Promise(r => { late.once('spawn', r); setTimeout(r, 10000) })
  await sleep(1500)
  check('a client that joins later finds both texts in its chunks', chunks.some(p => p.includes('Edited\n\n\nlast')) && chunks.some(p => p.includes('Hung')), `${chunks.length} chunks`)
  late.disconnect()
  console.log(`signs at ${bx} ${by} ${bz} and ${hx - 1} ${by} ${bz}`)
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
if (!watch) setTimeout(() => { console.log('TIMEOUT'); finish() }, 60000)
