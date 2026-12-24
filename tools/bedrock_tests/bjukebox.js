// Bedrock check of jukeboxes and music discs against a creative-mode Flint: a disc clicked
// into a jukebox starts its record sound and shows the "Now playing" popup over the hotbar,
// a click pops the disc out and silences the jukebox, and a chest on top makes a playlist:
// a disc put into the chest is taken by the jukebox and played.
// usage: node bjukebox.js <port>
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

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Deejay', raknetBackend: 'jsp-raknet', version: '1.26.70' })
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
  const use = (x, y, z, face, cy) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: face === undefined ? 1 : face, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: cy === undefined ? 0.4 : cy, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  let held = 0
  const hold = async (name) => {
    if (held) await request([{ type_id: 'destroy', legacy_type_id: 4, count: 1, source: slot('hotbar', 0, held) }])
    held = name ? await pick(name, 1, 0) : 0
  }
  const at = (p, x, y, z) => p.position.x === x && p.position.y === y && p.position.z === z
  const block = (n, x, y, z) => { const u = since('update_block', n).filter(p => at(p, x, y, z)).pop(); return u ? u.block_runtime_id >>> 0 : undefined }
  // The music started at a block since packet number n of play_sound (places in eighths), and the
  // sounds that were stopped since number n of clientbound_update_sound_data.
  const music = (n, x, y, z) => since('play_sound', n).filter(p => Math.floor(p.coordinates.x / 8) === x && Math.floor(p.coordinates.y / 8) === y && Math.floor(p.coordinates.z / 8) === z)
  const sounds = (n, x, y, z) => music(n, x, y, z).map(p => p.name)
  const stops = n => count('clientbound_update_sound_data') - n
  // The "Now playing" popups since packet number n of text.
  const popups = n => since('text', n).filter(p => p.type === 'jukebox_popup')
  const playing = (p, name) => p && p.message === 'record.nowPlaying' && short(p.parameters) === short([`%item.record_${name}.desc`])

  // ---- a disc goes in and comes out ----
  let upd = count('update_block')
  await hold('minecraft:jukebox')
  use(bx, by - 1, bz, 1); await sleep(400)
  check('a jukebox was placed', block(upd, bx, by, bz) === blockId('minecraft:jukebox', {}), short(since('update_block', upd)))
  await hold('minecraft:music_disc_13')
  let snd = count('play_sound'), txt = count('text')
  use(bx, by, bz, 1); await sleep(500)
  check('a disc clicked into the jukebox starts its record', short(sounds(snd, bx, by, bz)) === short(['record.13']), short(since('play_sound', snd)))
  check('with the "Now playing" popup over the hotbar', popups(txt).length === 1 && playing(popups(txt)[0], '13'), short(since('text', txt)))
  check('and the client is told that it is a record', count('record_started') === 1)
  await hold(null)
  const stopped = count('clientbound_update_sound_data')
  snd = count('play_sound'); txt = count('text'); let ents = count('add_item_entity')
  use(bx, by, bz, 1); await sleep(500)
  check('a click silences the jukebox', stops(stopped) === 1 && sounds(snd, bx, by, bz).length === 0, short(since('play_sound', snd)))
  const drop = since('add_item_entity', ents).pop()
  check('and the disc pops out', drop && drop.item.network_id === ids['minecraft:music_disc_13'], short(since('add_item_entity', ents)))
  check('with no popup', popups(txt).length === 0, short(popups(txt)))

  // ---- a stick does nothing ----
  await hold('minecraft:stick')
  snd = count('play_sound')
  use(bx, by, bz, 1); await sleep(400)
  check('a stick starts nothing', sounds(snd, bx, by, bz).length === 0, short(since('play_sound', snd)))

  // ---- a chest on top makes a playlist ----
  await hold('minecraft:chest')
  upd = count('update_block')
  use(bx, by, bz, 1); await sleep(400)
  check('a chest is placed on the empty jukebox', block(upd, bx, by + 1, bz) !== undefined && block(upd, bx, by + 1, bz) !== blockId('minecraft:air', {}), short(since('update_block', upd)))
  await hold(null)
  const cat = await pick('minecraft:music_disc_cat', 1, 1)
  let opens = count('container_open')
  use(bx, by + 1, bz, 1); await sleep(500)
  const o = since('container_open', opens).pop()
  check('the chest opens as a chest', o && o.window_type === 'container', short(since('container_open', opens)))
  snd = count('play_sound'); txt = count('text'); let inv = count('inventory_slot')
  const r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 1, cat), destination: slot('container', 5, 0) }])
  check('a disc goes into the chest', r && r.status === 'ok', short(r))
  await sleep(700)
  check('the jukebox takes it and plays it', short(sounds(snd, bx, by, bz)) === short(['record.cat']), short(since('play_sound', snd)))
  check('without a popup, as nobody put it in', popups(txt).length === 0, short(since('text', txt)))
  const gone = since('inventory_slot', inv).filter(p => p.slot === 5 && o && p.window_id === o.window_id).pop()
  check('and the open chest shows the slot empty', gone && gone.item.network_id === 0, short(since('inventory_slot', inv)))
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('TIMEOUT'); finish() }, 60000)
