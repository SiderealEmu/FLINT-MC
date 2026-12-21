// Bedrock check of books and lecterns against a creative-mode Flint: a book and quill takes
// page edits one at a time (BookEdit: replace, add, swap, delete) and comes back to the
// client with its pages; put on a lectern it is sent as a Lectern block actor with the book,
// the page and the page count; LecternUpdate turns the page and pulses the lectern; signing
// makes a written book with title and author; a survival punch pops the book off.
// The server must read console commands from a file (the bot is made an operator to change
// its game mode): node bbook.js <port> <console file>
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 700) }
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
// NBT as the library reads it, turned into plain values.
function plain(n) {
  if (n === null || typeof n !== 'object') return n
  if (Array.isArray(n)) return n.map(plain)
  if (n.type === 'compound') { const o = {}; for (const k of Object.keys(n.value)) o[k] = plain(n.value[k]); return o }
  if (n.type === 'list') return (n.value.value || []).map(v => n.value.type === 'compound' ? plain({ type: 'compound', value: v }) : plain(v))
  if (n.type !== undefined && n.value !== undefined) return plain(n.value)
  const o = {}; for (const k of Object.keys(n)) o[k] = plain(n[k]); return o
}

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Scribbler', raknetBackend: 'jsp-raknet', version: '1.26.70' })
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
  const use = (x, y, z, face, click) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: face === undefined ? 1 : face, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: click || { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  let held = 0, heldCount = 0
  const hold = async (name, n) => {
    if (held) await request([{ type_id: 'destroy', legacy_type_id: 4, count: heldCount, source: slot('hotbar', 0, held) }])
    heldCount = n || 1
    held = name ? await pick(name, heldCount, 0) : 0
  }
  let tick = 0n
  const input = extra => c.queue('player_auth_input', Object.assign({
    pitch: 0, yaw: 0, position: { x: sg.x, y: sg.y, z: sg.z }, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  }, extra || {}))
  const run = async cmd => {
    c.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(500)
  }
  const at = (p, x, y, z) => p.position.x === x && p.position.y === y && p.position.z === z
  const blocks = (n, x, y, z) => since('update_block', n).filter(p => at(p, x, y, z)).map(p => p.block_runtime_id >>> 0)
  const actor = (n, x, y, z) => { const a = since('block_entity_data', n).filter(p => at(p, x, y, z)).pop(); return a && plain(a.nbt) }
  // The item the server last put into a hotbar slot, with its NBT as plain values.
  const hotbar = (n, s) => {
    const p = since('inventory_slot', n).filter(p => p.slot === s && (p.window_id === 'inventory' || p.window_id === 0)).pop()
    if (!p) return undefined
    const nbt = p.item.extra && p.item.extra.nbt && p.item.extra.nbt.nbt
    return { id: p.item.network_id, count: p.item.count, tag: nbt ? plain(nbt) : {} }
  }
  const edit = p => c.queue('book_edit', Object.assign({ inventory_slot: 0 }, p))
  const texts = pages => (pages || []).map(p => p.text)
  const lecterns = powered => ['south', 'west', 'north', 'east'].map(d => blockId('minecraft:lectern', { 'minecraft:cardinal_direction': { string: d }, powered_bit: { byte: powered } }))

  // ---- writing in a book and quill ----
  await hold('minecraft:writable_book')
  let inv = count('inventory_slot')
  edit({ type: 'replace_page', page_number: 0, text: 'first', photo_name: '' })
  edit({ type: 'replace_page', page_number: 1, text: 'second', photo_name: '' })
  edit({ type: 'replace_page', page_number: 2, text: 'third', photo_name: '' })
  await sleep(400)
  let h = hotbar(inv, 0)
  check('pages written one by one are kept in the book and quill', h && h.id === ids['minecraft:writable_book'] && short(texts(h.tag.pages)) === short(['first', 'second', 'third']), short(since('inventory_slot', inv)))
  inv = count('inventory_slot')
  edit({ type: 'swap_pages', page1: 0, page2: 2 })
  await sleep(300)
  h = hotbar(inv, 0)
  check('two pages swap places', h && short(texts(h.tag.pages)) === short(['third', 'second', 'first']), short(since('inventory_slot', inv)))
  inv = count('inventory_slot')
  edit({ type: 'delete_page', page_number: 1 })
  await sleep(300)
  h = hotbar(inv, 0)
  check('a page is deleted', h && short(texts(h.tag.pages)) === short(['third', 'first']), short(since('inventory_slot', inv)))
  inv = count('inventory_slot')
  edit({ type: 'add_page', page_number: 1, text: 'middle', photo_name: '' })
  await sleep(300)
  h = hotbar(inv, 0)
  check('a page is added in between', h && short(texts(h.tag.pages)) === short(['third', 'middle', 'first']), short(since('inventory_slot', inv)))
  inv = count('inventory_slot')
  edit({ type: 'replace_page', page_number: 77, text: 'far too far', photo_name: '' })
  edit({ inventory_slot: 3, type: 'replace_page', page_number: 0, text: 'no book here', photo_name: '' })
  await sleep(300)
  check('a page past the fiftieth and an edit of an empty slot change nothing', hotbar(inv, 0) === undefined && hotbar(inv, 3) === undefined, short(since('inventory_slot', inv)))

  // ---- the book on a lectern ----
  const lx = bx, lz = bz
  const book = held
  held = 0     // keep the book: it moves to slot 1 while the lectern is placed
  await request([{ type_id: 'take', legacy_type_id: 0, count: 1, source: slot('hotbar', 0, book), destination: slot('hotbar', 1, 0) }])
  await hold('minecraft:lectern')
  let upd = count('update_block'), be = count('block_entity_data')
  use(lx, by - 1, lz); await sleep(500)
  check('a lectern was placed', blocks(upd, lx, by, lz).some(b => lecterns(0).includes(b)), short(since('update_block', upd)))
  let a = actor(be, lx, by, lz)
  check('with an empty Lectern block actor', a && a.id === 'Lectern' && !a.hasBook, short(a))
  await hold(null)
  const moved = await request([{ type_id: 'take', legacy_type_id: 0, count: 1, source: slot('hotbar', 1, book), destination: slot('hotbar', 0, 0) }])
  check('the book is back in the hand', moved && moved.status === 'ok', short(moved))
  be = count('block_entity_data'); let snd = count('level_sound_event')
  use(lx, by, lz); await sleep(500)
  a = actor(be, lx, by, lz)
  check('a book clicked onto the lectern is sent with its block actor', a && a.hasBook === 1 && a.book && a.book.Name === 'minecraft:writable_book', short(a))
  check('with the pages of the book', a && a.book && a.book.tag && short(texts(a.book.tag.pages)) === short(['third', 'middle', 'first']), short(a))
  check('opened at the first page of three', a && a.page === 0 && a.totalPages === 3, short(a))
  check('with the sound of a book put down', since('level_sound_event', snd).some(p => p.sound_id === 'item.book.put'), short(since('level_sound_event', snd).map(p => p.sound_id)))

  // ---- turning the page ----
  upd = count('update_block'); be = count('block_entity_data')
  c.queue('lectern_update', { page: 2, page_count: 3, position: { x: lx, y: by, z: lz } })
  await sleep(600)
  a = actor(be, lx, by, lz)
  check('a turned page reaches the block actor', a && a.page === 2 && a.hasBook === 1, short(a))
  const seq = blocks(upd, lx, by, lz)
  const on = seq.findIndex(b => lecterns(1).includes(b))
  check('and the lectern gives a short redstone pulse', on >= 0 && seq.slice(on + 1).some(b => lecterns(0).includes(b)), short(seq))
  be = count('block_entity_data')
  c.queue('lectern_update', { page: 9, page_count: 3, position: { x: lx, y: by, z: lz } })
  c.queue('lectern_update', { page: 0, page_count: 3, position: { x: lx + 40, y: by, z: lz } })
  await sleep(400)
  check('a page past the end and a lectern out of reach change nothing', actor(be, lx, by, lz) === undefined, short(since('block_entity_data', be)))

  // ---- signing ----
  inv = count('inventory_slot')
  edit({ type: 'sign', title: 'My Tale', author: 'Somebody Else', xuid: '' })
  await sleep(400)
  h = hotbar(inv, 0)
  check('signing turns the book and quill into a written book', h && h.id === ids['minecraft:written_book'], short(since('inventory_slot', inv)))
  check('with its title and the signer as the author', h && h.tag.title === 'My Tale' && h.tag.author === 'Scribbler', short(h))
  check('and the pages as they were written', h && short(texts(h.tag.pages)) === short(['third', 'middle', 'first']) && h.tag.generation === 0, short(h))
  inv = count('inventory_slot')
  edit({ type: 'replace_page', page_number: 0, text: 'changed after signing', photo_name: '' })
  await sleep(300)
  check('a signed book takes no more edits', hotbar(inv, 0) === undefined, short(since('inventory_slot', inv)))

  // ---- a survival punch takes the book off the lectern ----
  fs.appendFileSync(consoleFile, 'op Scribbler\n')
  await sleep(800)
  await run('/gamemode survival')
  be = count('block_entity_data'); let ents = count('add_item_entity')
  input({ block_action: [{ action: 'start_break', position: { x: lx, y: by, z: lz }, face: 1 }] })
  await sleep(150)
  input({ block_action: [{ action: 'abort_break', position: { x: lx, y: by, z: lz }, face: 1 }] })
  await sleep(500)
  a = actor(be, lx, by, lz)
  check('a punch takes the book off the lectern', a && !a.hasBook && !a.book, short(a))
  const drop = since('add_item_entity', ents).find(e => e.item.network_id === ids['minecraft:writable_book'])
  check('and drops it', drop, short(since('add_item_entity', ents)))
  await run('/gamemode creative')
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('TIMEOUT'); finish() }, 60000)
