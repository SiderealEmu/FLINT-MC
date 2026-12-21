// Bedrock check of decorated pots, chiseled bookshelves and shelves against a creative-mode
// Flint (so the hand keeps what it puts down): a pot is sent as a DecoratedPot block actor with its four sides, an item clicked in
// wobbles it (animation 2) and shows in the actor, another kind is refused (animation 1); a
// book clicked into a bookshelf changes the block's books_stored bits and comes out again; a
// shelf is sent as a Shelf block actor that lists what lies on it.
// usage: node bshelf.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 600) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

// A block state's network id: the FNV-1a hash of its NBT (name, then states in key order).
function blockId(name, states) {
  const str = s => { const b = Buffer.from(s); const l = Buffer.alloc(2); l.writeUInt16LE(b.length); return Buffer.concat([l, b]) }
  const parts = [Buffer.from([0x0a, 0, 0, 0x08]), str('name'), str(name), Buffer.from([0x0a]), str('states')]
  for (const k of Object.keys(states).sort()) {
    const v = states[k]
    if (v.byte !== undefined) parts.push(Buffer.from([1]), str(k), Buffer.from([v.byte]))
    else if (v.string !== undefined) parts.push(Buffer.from([8]), str(k), str(v.string))
    else { const b = Buffer.alloc(4); b.writeInt32LE(v.int); parts.push(Buffer.from([3]), str(k), b) }
  }
  parts.push(Buffer.from([0, 0]))
  let h = 0x811c9dc5
  for (const b of Buffer.concat(parts)) { h ^= b; h = Math.imul(h, 0x01000193) >>> 0 }
  return h
}

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Potter', raknetBackend: 'jsp-raknet', version: '1.26.70' })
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
// A value inside a block actor's NBT.
const val = (a, ...path) => { let v = a && a.nbt && a.nbt.value; for (const k of path) v = v && v[k] && v[k].value; return v }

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
  // Click a block: on top by default, or on its north face (the front of a block placed by
  // a player who looks south) at `cx` from the west edge and `cy` from the bottom.
  const use = (x, y, z, face, click) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: face === undefined ? 1 : face, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: click || { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  const front = (x, y, z, cx, cy) => use(x, y, z, 2, { x: cx, y: cy, z: 0 })
  let held = 0, heldCount = 0
  const hold = async (name, n) => {
    if (held) await request([{ type_id: 'destroy', legacy_type_id: 4, count: heldCount, source: slot('hotbar', 0, held) }])
    heldCount = n || 1
    held = name ? await pick(name, heldCount, 0) : 0
  }
  const at = (p, x, y, z) => p.position.x === x && p.position.y === y && p.position.z === z
  const block = (n, x, y, z) => { const u = since('update_block', n).filter(p => at(p, x, y, z)).pop(); return u ? u.block_runtime_id >>> 0 : undefined }
  const actor = (n, x, y, z) => since('block_entity_data', n).filter(p => at(p, x, y, z)).pop()
  const sounds = (n, x, y, z) => since('level_sound_event', n).filter(p => Math.floor(p.position.x) === x && Math.floor(p.position.y) === y && Math.floor(p.position.z) === z).map(p => p.sound_id)
  const named = n => since('play_sound', n).map(p => [p.name, Math.round(p.pitch * 10000) / 10000])
  const items = a => { const l = val(a, 'Items'); return (l && l.value) || [] }
  const names = a => items(a).map(i => i.Name && i.Name.value)

  // ---- a decorated pot ----
  const px = bx, pz = bz
  let upd = count('update_block'), be = count('block_entity_data')
  await hold('minecraft:decorated_pot')
  use(px, by - 1, pz); await sleep(500)
  const pots = [0, 1, 2, 3].map(d => blockId('minecraft:decorated_pot', { direction: { int: d } }))
  check('a decorated pot was placed', pots.includes(block(upd, px, by, pz)), short(since('update_block', upd)))
  await hold('minecraft:stone', 3)
  be = count('block_entity_data'); let ps = count('play_sound')
  use(px, by, pz); await sleep(500)
  let a = actor(be, px, by, pz)
  check('an item clicked in is sent with the pot block actor', val(a, 'id') === 'DecoratedPot' && val(a, 'item', 'Name') === 'minecraft:stone', short(a))
  check('which lists its four sides, plain ones as bricks', short(val(a, 'sherds') && val(a, 'sherds').value) === short(['minecraft:brick', 'minecraft:brick', 'minecraft:brick', 'minecraft:brick']), short(val(a, 'sherds')))
  check('and wobbles the pot (animation 2)', val(a, 'animation') === 2, short(a))
  check('with the insert sound, a little higher for every item', short(named(ps)) === short([['block.decorated_pot.insert', Math.round((0.7 + 0.5 * 1 / 64) * 10000) / 10000]]), short(since('play_sound', ps)))
  await hold('minecraft:dirt')
  be = count('block_entity_data'); let snd = count('level_sound_event')
  use(px, by, pz); await sleep(500)
  a = actor(be, px, by, pz)
  check('another kind of item is refused (animation 1)', val(a, 'animation') === 1 && val(a, 'item', 'Name') === 'minecraft:stone', short(a))
  check('with the sound of a refusal', sounds(snd, px, by, pz).includes('block.decorated_pot.insert_fail'), short(since('level_sound_event', snd)))

  // ---- a chiseled bookshelf ----
  const sx = bx + 2, sz = bz
  await hold('minecraft:chiseled_bookshelf')
  upd = count('update_block')
  use(sx, by - 1, sz); await sleep(500)
  const shelfIds = books => [0, 1, 2, 3].map(d => blockId('minecraft:chiseled_bookshelf', { books_stored: { int: books }, direction: { int: d } }))
  check('a chiseled bookshelf was placed', shelfIds(0).includes(block(upd, sx, by, sz)), short(since('update_block', upd)))
  await hold('minecraft:book')
  upd = count('update_block'); snd = count('level_sound_event')
  front(sx, by, sz, 0.5, 0.9); await sleep(500)
  check('a book clicked onto the top middle fills the second slot', shelfIds(2).includes(block(upd, sx, by, sz)), short(since('update_block', upd)))
  check('with the insert sound', sounds(snd, sx, by, sz).includes('insert'), short(since('level_sound_event', snd)))
  upd = count('update_block'); snd = count('level_sound_event')
  front(sx, by, sz, 0.5, 0.9); await sleep(500)
  check('a click on the book takes it out again', shelfIds(0).includes(block(upd, sx, by, sz)), short(since('update_block', upd)))
  check('with the pickup sound', sounds(snd, sx, by, sz).includes('pickup'), short(since('level_sound_event', snd)))
  heldCount = 2     // the book came back into the hand, next to the one a creative player kept
  await hold('minecraft:enchanted_book')
  upd = count('update_block'); snd = count('level_sound_event')
  front(sx, by, sz, 0.1, 0.1); await sleep(500)
  check('an enchanted book fills the last slot', shelfIds(32).includes(block(upd, sx, by, sz)), short(since('update_block', upd)))
  check('with its own sound', sounds(snd, sx, by, sz).includes('insert_enchanted'), short(since('level_sound_event', snd)))

  // ---- a shelf ----
  const tx = bx - 2, tz = bz
  await hold('minecraft:oak_shelf')
  upd = count('update_block'); be = count('block_entity_data')
  use(tx, by - 1, tz); await sleep(500)
  check('a shelf was placed', block(upd, tx, by, tz) !== undefined && block(upd, tx, by, tz) !== blockId('minecraft:air', {}), short(since('update_block', upd)))
  await hold('minecraft:diamond', 7)
  be = count('block_entity_data'); snd = count('level_sound_event')
  front(tx, by, tz, 0.9, 0.5); await sleep(500)
  a = actor(be, tx, by, tz)
  check('a stack clicked onto the left slot is sent with the shelf block actor', val(a, 'id') === 'Shelf' && short(names(a)) === short(['minecraft:diamond', '', '']), short(a))
  const first = items(a)[0]
  check('the whole stack', first && first.Count && first.Count.value === 7, short(first))
  check('with the sound of an item put down', sounds(snd, tx, by, tz).includes('place_item'), short(since('level_sound_event', snd)))
  await hold('minecraft:stick')
  be = count('block_entity_data'); snd = count('level_sound_event')
  front(tx, by, tz, 0.1, 0.5); await sleep(500)
  a = actor(be, tx, by, tz)
  check('a second stack goes onto the right slot', short(names(a)) === short(['minecraft:diamond', '', 'minecraft:stick']), short(a))
  await hold(null)
  be = count('block_entity_data'); snd = count('level_sound_event'); let inv = count('inventory_slot')
  front(tx, by, tz, 0.9, 0.5); await sleep(500)
  a = actor(be, tx, by, tz)
  check('an empty hand takes a stack off the shelf', short(names(a)) === short(['', '', 'minecraft:stick']), short(a))
  const back = since('inventory_slot', inv).filter(p => p.slot === 0 && p.item.network_id === ids['minecraft:diamond']).pop()
  check('into the hand', back && back.item.count === 7, short(since('inventory_slot', inv)))
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('TIMEOUT'); finish() }, 60000)
