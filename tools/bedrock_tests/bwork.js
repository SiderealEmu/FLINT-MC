// Bedrock work block check against a creative-mode Flint: the stonecutter (a stonecutter
// recipe from CraftingData, results_deprecated, consume and take from the created output),
// smithing table (netherite upgrade through its smithing_transform recipe), anvil (renaming
// through an optional craft with the name in the request's filter strings), enchanting table
// (player_enchant_options offers, enchanting through an offer's recipe id) and grindstone
// (craft_grindstone_request strips the enchantments), and screens handing inputs back on close.
// usage: node bwork.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Worker', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
// What the server last said each hotbar slot holds: [stack id, count].
const hot = {}
function track(name, p) {
  if (name === 'item_stack_response') {
    for (const r of p.responses) {
      if (r.status !== 'ok') continue
      for (const g of r.containers || []) {
        if (g.slot_type.container_id !== 'hotbar' && g.slot_type.container_id !== 'hotbar_and_inventory') continue
        for (const s of g.slots) if (s.slot < 9) hot[s.slot] = [s.item_stack_id || 0, s.count]
      }
    }
  } else if (name === 'inventory_slot' && p.window_id === 'inventory' && p.slot < 9) {
    hot[p.slot] = [p.item.stack_id || 0, p.item.network_id ? p.item.count : 0]
  } else if (name === 'inventory_content' && p.window_id === 'inventory') {
    p.input.slice(0, 9).forEach((it, i) => { hot[i] = [it.stack_id || 0, it.network_id ? it.count : 0] })
  }
}
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params); track(d.data.name, d.data.params) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })

let reqId = -1
const responses = () => (got.item_stack_response || []).flatMap(p => p.responses)
async function request(actions, names) {
  const id = reqId; reqId -= 2
  c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: names || [], cause: 'chat_public' }] })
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
const ok = r => r && r.status === 'ok'
// player_enchant_options carries the recipe id as an unsigned varint (gophertunnel); this
// client library reads it as a zigzag one, so undo that.
const unzig = v => v >= 0 ? v * 2 : -v * 2 - 1

c.once('spawn', async () => {
  await sleep(1500)
  const reg = got.item_registry && got.item_registry[0]
  const ids = {}
  const names = {}
  for (const e of (reg && reg.itemstates) || []) { ids[e.name] = e.runtime_id; names[e.runtime_id] = e.name }
  const creative = got.creative_content[0].items
  const cd = got.crafting_data[0]
  const stacks = {}   // hotbar slot -> stack id
  const pick = async (name, n, hotbar) => {
    const e = creative.find(x => x.item.network_id === ids[name])
    if (!e) { check(`${name} in the creative inventory`, false); return 0 }
    const h = hot[hotbar]
    if (h && h[1] > 0) await request([{ type_id: 'destroy', legacy_type_id: 4, count: h[1], source: slot('hotbar', hotbar, h[0]) }])
    const r = await request([{ type_id: 'craft_creative', legacy_type_id: 12, item_id: e.entry_id, times_crafted: 1 },
      { type_id: 'take', legacy_type_id: 0, count: n, source: slot('creative_output', 50, 0), destination: slot('hotbar', hotbar, 0) }])
    const s = slotOf(r, 'hotbar', hotbar)
    stacks[hotbar] = s ? s.item_stack_id : 0
    return stacks[hotbar]
  }
  const sg = got.start_game[0].player_position
  const bx = Math.floor(sg.x), by = Math.round(sg.y - 1.62), bz = Math.floor(sg.z) + 2
  const use = (x, y, z) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: sg, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  const place = async (name, x) => {
    await pick(name, 1, 0)
    use(x, by - 1, bz); await sleep(300)
  }
  const open = async (x, type) => {
    const n = count('container_open')
    use(x, by, bz); await sleep(400)
    return since('container_open', n).find(p => p.window_type === type && p.coordinates.x === x)
  }
  const close = async (o) => { c.queue('container_close', { window_id: o.window_id, window_type: o.window_type, server: false }); await sleep(300) }
  // Move `n` items from hotbar slot `h` into a screen slot.
  const put = async (h, n, container, s) => {
    const r = await request([{ type_id: 'place', legacy_type_id: 1, count: n, source: slot('hotbar', h, (hot[h] || [0])[0]), destination: slot(container, s, 0) }])
    const d = slotOf(r, container, s)
    if (ok(r)) stacks[h] = 0
    return d
  }
  const finishAll = () => finish()

  // ---- stonecutter: stone into slabs ----
  const S = bx, M = bx + 2, A = bx + 4, E = bx - 2, G = bx - 4
  await place('minecraft:stonecutter_block', S)
  let o = await open(S, 'stonecutter')
  check('stonecutter opened (stonecutter window)', o, short(since('container_open', 0).slice(-1)))
  if (!o) return finishAll()
  const outName = r => r.output && r.output[0] && names[r.output[0].network_id]
  const slab = cd.shapeless_recipes.find(r => r.block === 'stonecutter' && r.input.length === 1 && r.input[0].name === 'minecraft:stone' && r.output[0].count === 2)
  check('a stone stonecutter recipe making two (slabs) in CraftingData', slab, short(cd.shapeless_recipes.filter(r => r.block === 'stonecutter').slice(0, 1)))
  await pick('minecraft:stone', 3, 1)
  let d = await put(1, 3, 'stonecutter_input', 3)
  check('three stone in stonecutter_input', d && d.count === 3, short(d))
  let r = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: slab ? slab.network_id : 0, times_crafted: 1 },
    { type_id: 'results_deprecated', legacy_type_id: 20, result_items: [], times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('stonecutter_input', 3, d && d.item_stack_id) },
    { type_id: 'take', legacy_type_id: 0, count: 2, source: slot('creative_output', 50, 0), destination: slot('hotbar', 2, 0) }])
  check('cutting one stone is accepted', ok(r), short(r))
  check('it leaves two stone', (slotOf(r, 'stonecutter_input', 3) || {}).count === 2, short(r))
  check('and two slabs land in the hotbar', (slotOf(r, 'hotbar', 2) || {}).count === 2, short(r))
  if (ok(r)) stacks[2] = slotOf(r, 'hotbar', 2).item_stack_id
  r = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: slab ? slab.network_id : 0, times_crafted: 5 },
    { type_id: 'consume', legacy_type_id: 5, count: 5, source: slot('stonecutter_input', 3, 0) },
    { type_id: 'take', legacy_type_id: 0, count: 10, source: slot('creative_output', 50, 0), destination: slot('hotbar', 3, 0) }])
  check('cutting more stone than there is is refused', r && r.status === 'error', short(r))
  let inv = count('inventory_slot') + count('inventory_content')
  await close(o)
  const back = since('inventory_slot', 0).concat(since('inventory_content', 0)).slice(-12)
  check('closing hands the stone back (an inventory update arrives)', count('inventory_slot') + count('inventory_content') > inv, short(back))

  // ---- smithing table: netherite upgrade ----
  await place('minecraft:smithing_table', M)
  o = await open(M, 'smithing_table')
  check('smithing table opened (smithing_table window)', o, short(since('container_open', 0).slice(-1)))
  if (!o) return finishAll()
  const up = cd.smithing_transform_recipes.find(x => x.base && x.base.name === 'minecraft:diamond_sword')
  check('a diamond sword upgrade in CraftingData', up, short(cd.smithing_transform_recipes.slice(0, 1)))
  await pick('minecraft:netherite_upgrade_smithing_template', 1, 1)
  await pick('minecraft:diamond_sword', 1, 2)
  await pick('minecraft:netherite_ingot', 1, 3)
  const t = await put(1, 1, 'smithing_table_template', 53)
  const b = await put(2, 1, 'smithing_table_input', 51)
  const m = await put(3, 1, 'smithing_table_material', 52)
  check('template, sword and ingot placed', t && b && m, short([t, b, m]))
  r = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: up ? up.network_id : 0, times_crafted: 1 },
    { type_id: 'results_deprecated', legacy_type_id: 20, result_items: [], times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('smithing_table_template', 53, t && t.item_stack_id) },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('smithing_table_input', 51, b && b.item_stack_id) },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('smithing_table_material', 52, m && m.item_stack_id) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 4, 0) }])
  check('the upgrade is accepted', ok(r), short(r))
  check('and uses all three inputs', ok(r) && [53, 51, 52].every(i => {
    const g = r.containers.find(g => g.slots.some(s => s.slot === i)); const s = g && g.slots.find(s => s.slot === i); return s && s.count === 0
  }), short(r))
  const swordInv = since('inventory_slot', 0).slice(-5)
  await close(o)

  // ---- anvil: rename an iron sword ----
  await place('minecraft:anvil', A)
  o = await open(A, 'anvil')
  check('anvil opened (anvil window)', o, short(since('container_open', 0).slice(-1)))
  if (!o) return finishAll()
  await pick('minecraft:iron_sword', 1, 1)
  d = await put(1, 1, 'anvil_input', 1)
  check('an iron sword in anvil_input', d && d.count === 1, short(d))
  r = await request([{ type_id: 'optional', legacy_type_id: 15, recipe_network_id: 0, filtered_string_index: 0 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('anvil_input', 1, d && d.item_stack_id) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 5, 0) }], ['Blade'])
  check('renaming it is accepted', ok(r), short(r))
  check('and the sword comes out named Blade', (slotOf(r, 'hotbar', 5) || {}).custom_name === 'Blade', short(r))
  r = await request([{ type_id: 'optional', legacy_type_id: 15, recipe_network_id: 0, filtered_string_index: 0 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('anvil_input', 1, 0) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 6, 0) }], ['Again'])
  check('an empty anvil makes nothing', r && r.status === 'error', short(r))
  const anvilEvents = count('level_event')
  await close(o)

  // ---- enchanting table: offers and enchanting ----
  await place('minecraft:enchanting_table', E)
  const opts0 = count('player_enchant_options')
  o = await open(E, 'enchantment')
  check('enchanting table opened (enchantment window)', o, short(since('container_open', 0).slice(-1)))
  if (!o) return finishAll()
  await pick('minecraft:iron_pickaxe', 1, 1)
  await pick('minecraft:lapis_lazuli', 10, 2)
  const pk = await put(1, 1, 'enchanting_input', 14)
  const lp = await put(2, 10, 'enchanting_lapis', 15)
  check('pickaxe and lapis placed', pk && lp && lp.count === 10, short([pk, lp]))
  await sleep(300)
  // Without bookshelves a low roll can leave the dearer offers empty, so take what came.
  const offers = since('player_enchant_options', opts0).filter(p => p.options.length > 0).pop()
  check('enchanting offers arrive', offers, short(since('player_enchant_options', opts0)))
  if (!offers) return finishAll()
  const top = offers.options[offers.options.length - 1]
  check('each offer names its enchantments', offers.options.every(x => x.equip_enchants.length + x.held_enchants.length + x.self_enchants.length > 0 && x.cost > 0), short(offers.options))
  const before = count('player_enchant_options')
  r = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: unzig(top.option_id), times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('enchanting_input', 14, pk && pk.item_stack_id) },
    { type_id: 'place', legacy_type_id: 1, count: 1, source: slot('creative_output', 50, 0), destination: slot('enchanting_input', 14, 0) }])
  check('enchanting with the top offer is accepted', ok(r), short(r))
  const ench = slotOf(r, 'enchanting_input', 14)
  check('the enchanted pickaxe is back in the input slot', ench && ench.count === 1 && ench.item_stack_id !== (pk && pk.item_stack_id), short(r))
  await sleep(300)
  const after = since('player_enchant_options', before)
  check('the offers clear for an enchanted item', after.length && after[after.length - 1].options.length === 0, short(after))
  // Take the pickaxe out for the grindstone.
  r = await request([{ type_id: 'take', legacy_type_id: 0, count: 1, source: slot('enchanting_input', 14, ench && ench.item_stack_id), destination: slot('hotbar', 1, 0) }])
  check('taking the pickaxe out works', ok(r), short(r))
  if (ok(r)) stacks[1] = slotOf(r, 'hotbar', 1).item_stack_id
  await close(o)

  // ---- grindstone: strip the pickaxe's enchantments ----
  await place('minecraft:grindstone', G)
  o = await open(G, 'grindstone')
  check('grindstone opened (grindstone window)', o, short(since('container_open', 0).slice(-1)))
  if (!o) return finishAll()
  d = await put(1, 1, 'grindstone_input', 16)
  check('the enchanted pickaxe in grindstone_input', d && d.count === 1, short(d))
  const ents = count('add_entity') + count('spawn_experience_orb')
  r = await request([{ type_id: 'craft_grindstone_request', legacy_type_id: 16, recipe_network_id: 0, times_crafted: 1, cost: 0 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('grindstone_input', 16, d && d.item_stack_id) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 7, 0) }])
  check('grinding is accepted', ok(r), short(r))
  check('and the pickaxe lands in the hotbar', (slotOf(r, 'hotbar', 7) || {}).count === 1, short(r))
  await sleep(400)
  const orbs = since('add_entity', 0).filter(e => e.entity_type === 'minecraft:xp_orb').length
  check('grinding pays experience orbs', orbs > 0 || count('spawn_experience_orb') > 0, short(since('add_entity', 0).slice(-3)))
  const grindSlot = since('inventory_slot', 0).filter(p => p.slot === 7).pop()
  const bare = grindSlot && grindSlot.item && !(grindSlot.item.extra && grindSlot.item.extra.nbt && JSON.stringify(grindSlot.item.extra.nbt).includes('ench'))
  check('the ground pickaxe has no enchantments (if its slot was resent)', !grindSlot || bare, short(grindSlot))
  await close(o)

  // ---- loom: a red stripe on a banner ----
  const L = bx + 6
  await place('minecraft:loom', L)
  o = await open(L, 'loom')
  check('loom opened (loom window)', o, short(since('container_open', 0).slice(-1)))
  if (!o) return finishAll()
  await pick('minecraft:banner', 2, 1)
  await pick('minecraft:red_dye', 2, 2)
  const bn = await put(1, 2, 'loom_input', 9)
  const dy = await put(2, 2, 'loom_dye', 10)
  check('banners and dye placed', bn && dy && bn.count === 2 && dy.count === 2, short([bn, dy]))
  r = await request([{ type_id: 'craft_loom_request', legacy_type_id: 17, pattern: 'bs', times_crafted: 1 },
    { type_id: 'results_deprecated', legacy_type_id: 20, result_items: [], times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('loom_input', 9, bn && bn.item_stack_id) },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('loom_dye', 10, dy && dy.item_stack_id) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 3, 0) }])
  check('weaving a bottom stripe is accepted', ok(r), short(r))
  check('it uses one banner and one dye', (slotOf(r, 'loom_input', 9) || {}).count === 1 && (slotOf(r, 'loom_dye', 10) || {}).count === 1, short(r))
  check('and the striped banner lands in the hotbar', (slotOf(r, 'hotbar', 3) || {}).count === 1, short(r))
  r = await request([{ type_id: 'craft_loom_request', legacy_type_id: 17, pattern: 'flo', times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('loom_input', 9, 0) },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('loom_dye', 10, 0) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 4, 0) }])
  check('the flower pattern without its pattern item is refused', r && r.status === 'error', short(r))
  await close(o)
  // Place the striped banner: its block actor carries the colour and the stripe.
  const h3 = hot[3]
  if (hot[0] && hot[0][1] > 0) await request([{ type_id: 'destroy', legacy_type_id: 4, count: hot[0][1], source: slot('hotbar', 0, hot[0][0]) }])
  r = await request([{ type_id: 'take', legacy_type_id: 0, count: 1, source: slot('hotbar', 3, h3 && h3[0]), destination: slot('hotbar', 0, 0) }])
  check('moved the banner to slot 0', ok(r), short(r))
  const be0 = count('block_entity_data')
  use(bx - 6, by - 1, bz); await sleep(400)
  const actor = since('block_entity_data', be0).map(p => p.nbt).filter(n => JSON.stringify(n).includes('Banner')).pop()
  const txt = JSON.stringify(actor || {})
  check('a placed striped banner sends its block actor with the stripe', actor && txt.includes('"bs"') && txt.includes('Base'), short(since('block_entity_data', be0)))
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('timeout'); finish() }, 60000)
